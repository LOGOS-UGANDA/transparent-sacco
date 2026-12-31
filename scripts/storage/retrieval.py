"""Integrity verification for one request in an exclusively owned Storage session."""

import fcntl
import hashlib
import json
import os
import re
import stat
import tempfile
import time
from contextlib import contextmanager
from dataclasses import dataclass
from pathlib import Path

from .logosctl import CliError


@dataclass(frozen=True)
class Request:
    cid: str
    sha256: str
    length: int
    timeout: float
    local: bool = False
    reference: Path | None = None
    advertise: bool = False


@dataclass(frozen=True)
class Receiver:
    session: Path
    instance_id: str
    pid: int

    def check(self):
        try:
            state = json.loads((self.session/'daemon/state.json').read_text())
            if state['instance_id'] == self.instance_id and state['pid'] == self.pid:
                return
        except (OSError, ValueError, TypeError, KeyError):
            pass
        raise CliError('receiver_changed')


@dataclass
class Result:
    outcome: str = 'invalid_input'
    phase: str = 'validation'
    dispatch: str = 'not_attempted'
    completion: str = 'unobserved'
    cancellation: str = 'not_requested'
    deadline_source: str | None = None
    diagnostic: str | None = None
    session_id: str | None = None
    observed_size: int | None = None
    observed_sha256: str | None = None
    output: Path | None = None
    elapsed: float = 0.0


def private_directory(path):
    info = path.lstat()
    return stat.S_ISDIR(info.st_mode) and info.st_uid == os.getuid() and not (info.st_mode & 0o077)


@contextmanager
def receiver_lock(receiver, cli):
    # This advisory lock coordinates cooperating callers in a private lab. The
    # lab owner must keep unrelated CLI clients out of the receiver session.
    if cli.session.resolve() != receiver.session.resolve() or not private_directory(receiver.session):
        raise CliError('receiver_ownership')
    fd = os.open(receiver.session/'.deliverable-a.lock',
                 os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o600)
    try:
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError as exc:
            raise CliError('receiver_busy') from exc
        receiver.check()
        yield
    finally:
        os.close(fd)


def reserve(receiver, cid):
    # A marker survives caller crashes. Only the lab can confirm termination
    # and provide a fresh daemon instance; this verifier never clears markers.
    token = hashlib.sha256(json.dumps([receiver.instance_id, cid]).encode()).hexdigest()
    try:
        with (receiver.session/f'.deliverable-a-{token}').open('x'):
            pass
    except FileExistsError as exc:
        raise CliError('receiver_reserved') from exc


def matching_terminal(watcher, session, deadline, clock, *, settle=0.05, event_name='storageDownloadDone'):
    terminal = None
    until = deadline
    while clock() < until:
        event = watcher.receive(until)
        if event is None:
            break
        if (event.module != 'storage_module' or event.name != event_name
                or event.payload.get('sessionId') != session):
            continue
        if type(event.payload.get('success')) is not bool:
            raise CliError('protocol_error', 'invalid_terminal')
        if terminal is None:
            terminal = event.payload
            until = min(deadline, clock() + settle)
        elif terminal != event.payload:
            raise CliError('completion_conflict')
    return terminal


def observe_after_timeout(cli, watcher, receiver, result, clock, budget):
    deadline = clock() + budget
    try:
        receiver.check()
        result.cancellation = 'requested'
        cli.call('downloadCancel', 'str:'+result.session_id, deadline=min(deadline, clock() + 1.5))
        result.cancellation = 'acknowledged'
    except CliError as exc:
        if exc.kind == 'method_rejected':
            result.cancellation = 'rejected'
        result.diagnostic = exc.kind
    try:
        receiver.check()
        late = matching_terminal(watcher, result.session_id, deadline, clock)
        receiver.check()
        if late is not None:
            result.completion = 'success_after_deadline' if late['success'] else 'failure_after_deadline'
    except CliError as exc:
        result.completion = 'uncertain'
        result.diagnostic = exc.kind


def verify_bytes(path, request, result, deadline, clock):
    digest = hashlib.sha256()
    try:
        # O_NONBLOCK prevents a non-regular output from hanging before fstat.
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
        with os.fdopen(fd, 'rb') as downloaded:
            before = os.fstat(downloaded.fileno())
            if not stat.S_ISREG(before.st_mode):
                return 'output_invalid'
            result.observed_size = before.st_size
            if before.st_size != request.length:
                return 'integrity_mismatch'
            matches = True
            reference = (os.fdopen(os.open(request.reference, os.O_RDONLY | os.O_NOFOLLOW |
                                          os.O_NONBLOCK), 'rb') if request.reference else None)
            try:
                if reference and not stat.S_ISREG(os.fstat(reference.fileno()).st_mode):
                    return 'output_invalid'
                while block := downloaded.read(256 * 1024):
                    if clock() >= deadline:
                        raise CliError('caller_deadline')
                    digest.update(block)
                    if reference and reference.read(len(block)) != block:
                        matches = False
                if reference and reference.read(1):
                    matches = False
            finally:
                if reference:
                    reference.close()
            after = os.fstat(downloaded.fileno())
            named = path.lstat()
            if (before.st_size, before.st_mtime_ns, before.st_ino, before.st_dev) != (
                    after.st_size, after.st_mtime_ns, named.st_ino, named.st_dev):
                return 'output_invalid'
    except OSError:
        return 'output_invalid'
    result.observed_sha256 = digest.hexdigest()
    return 'verified' if matches and result.observed_sha256 == request.sha256.lower() else 'integrity_mismatch'


def valid_request(request):
    return (isinstance(request.cid, str) and 0 < len(request.cid) <= 1024
            and re.fullmatch(r'[A-Za-z0-9_-]+', request.cid)
            and isinstance(request.sha256, str) and re.fullmatch(r'[0-9a-fA-F]{64}', request.sha256)
            and type(request.length) is int and request.length >= 0
            and type(request.timeout) in (int, float) and 0 < request.timeout <= 3600 and type(request.local) is bool
            and type(request.advertise) is bool)


def retrieve(request, receiver, cli, work_dir, *, clock=time.monotonic):
    result = Result()
    if not valid_request(request):
        return result
    start = clock()
    try:
        if not private_directory(work_dir):
            raise CliError('receiver_ownership', 'work_directory_not_private')
        with receiver_lock(receiver, cli):
            result.phase = 'readiness'
            ready_by = clock() + 5
            status = cli.request('daemon', 'status', deadline=ready_by)
            if (not isinstance(status, dict) or not isinstance(status.get('daemon'), dict)
                    or status['daemon'].get('pid') != receiver.pid
                    or status['daemon'].get('status') != 'running'
                    or cli.call('isRunning', deadline=ready_by) is not True):
                raise CliError('receiver_not_ready')
            receiver.check()
            scratch = Path(tempfile.mkdtemp(prefix='retrieve-', dir=work_dir))
            partial = scratch/'unverified'
            deadline = clock() + request.timeout
            with cli.watch() as watcher:
                result.phase = 'watcher'
                watcher.ready(deadline)
                receiver.check()
                reserve(receiver, request.cid)
                if any(event.module == 'storage_module' and event.name == 'storageDownloadDone'
                       and event.payload.get('sessionId') == request.cid for event in watcher.pending()):
                    raise CliError('stale_event')
                result.phase = 'dispatch'
                result.dispatch = 'unknown'
                session = cli.call('downloadToUrl', 'str:'+request.cid, str(partial),
                                   str(request.local).lower(), '65536', 'false',
                                   str(request.advertise).lower(),
                                   deadline=deadline)
                if session != request.cid:
                    raise CliError('protocol_error', 'unexpected_session_id')
                result.dispatch = 'accepted'
                result.session_id = session
                result.phase = 'completion'
                receiver.check()
                terminal = matching_terminal(watcher, session, deadline, clock)
                receiver.check()
                if terminal is None or clock() >= deadline:
                    result.outcome = 'deadline_exceeded'
                    result.deadline_source = 'caller'
                    if terminal is None:
                        observe_after_timeout(cli, watcher, receiver, result, clock, 4)
                    else:
                        result.completion = ('success_after_deadline' if terminal['success']
                                             else 'failure_after_deadline')
                    return result
                result.completion = 'success' if terminal['success'] else 'failure'
                if not terminal['success']:
                    result.outcome = 'completion_failed'
                    return result
                result.phase = 'integrity'
                result.outcome = verify_bytes(partial, request, result, deadline, clock)
                receiver.check()
                if clock() >= deadline:
                    raise CliError('caller_deadline')
                if result.outcome == 'verified':
                    result.output = partial.rename(scratch/'verified')
    except (CliError, OSError) as exc:
        kind = exc.kind if isinstance(exc, CliError) else 'local_io_error'
        result.diagnostic = kind
        if result.phase == 'dispatch' and kind in ('invalid_cid', 'method_rejected', 'receiver_unavailable'):
            result.dispatch = 'rejected'
        if kind in ('cli_timeout', 'caller_deadline'):
            result.deadline_source = 'cli' if kind == 'cli_timeout' else 'caller'
        if kind == 'caller_deadline':
            result.outcome = ('receiver_not_ready' if result.phase == 'readiness'
                              else 'deadline_exceeded')
        elif kind == 'invalid_cid':
            result.outcome = 'invalid_input'
        elif kind == 'receiver_unavailable' and result.phase == 'readiness':
            result.outcome = 'receiver_not_ready'
        elif result.phase == 'dispatch' and kind in ('method_rejected', 'receiver_unavailable',
                                                     'transport_error', 'cli_error'):
            result.outcome = 'dispatch_failed'
        else:
            result.outcome = kind
    finally:
        result.elapsed = clock() - start
    return result
