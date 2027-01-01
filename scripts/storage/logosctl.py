"""Bounded subprocess and event handling for the pinned standalone CLI."""

import json
import os
import re
import selectors
import subprocess
import time
from collections import deque
from dataclasses import dataclass
from pathlib import Path


class CliError(Exception):
    def __init__(self, kind, detail=''):
        super().__init__(kind)
        self.kind = kind
        self.detail = detail


@dataclass(frozen=True)
class Event:
    module: str
    name: str
    payload: dict


class LogosCli:
    def __init__(self, executable, session: Path, env):
        self.executable = tuple(executable)
        self.session = session
        self.env = env

    def argv(self, *args):
        return (*self.executable, '--config-dir', str(self.session), *args)

    def run(self, *args, deadline):
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise CliError('caller_deadline')
        try:
            return subprocess.run(self.argv(*args), env=self.env, capture_output=True,
                                  text=True, timeout=remaining, check=False)
        except subprocess.TimeoutExpired as exc:
            raise CliError('caller_deadline') from exc
        except (OSError, UnicodeError) as exc:
            raise CliError('transport_error') from exc

    def request(self, *args, deadline):
        proc = self.run('--json', *args, deadline=deadline)
        try:
            reply = json.loads(proc.stdout)
        except ValueError as exc:
            raise CliError('protocol_error') from exc
        if isinstance(reply, dict):
            code, error = reply.get('code'), reply.get('error')
            if code == 'NO_DAEMON':
                raise CliError('receiver_unavailable')
            if isinstance(error, dict) and error.get('code') == 'timeout':
                raise CliError('cli_timeout')
            if reply.get('status') == 'error':
                raise CliError('cli_error')
        if proc.returncode:
            daemon = reply.get('daemon') if isinstance(reply, dict) else None
            if isinstance(daemon, dict) and daemon.get('status') in ('not_running', 'not_configured'):
                raise CliError('receiver_unavailable')
            raise CliError('transport_error')
        return reply

    def call(self, method, *args, deadline):
        reply = self.request('call', 'storage_module', method, *args, deadline=deadline)
        if (not isinstance(reply, dict) or reply.get('status') != 'ok'
                or reply.get('module') != 'storage_module' or reply.get('method') != method
                or 'result' not in reply):
            raise CliError('protocol_error')
        result = reply['result']
        if isinstance(result, dict) and 'success' in result:
            if result['success'] is False:
                error = result.get('error')
                if isinstance(error, str) and 'cannot parse cid' in error.lower():
                    raise CliError('invalid_cid')
                raise CliError('method_rejected')
            if result['success'] is not True or 'value' not in result:
                raise CliError('protocol_error')
            return result['value']
        if method in ('uploadUrl', 'downloadToUrl', 'downloadCancel', 'exists',
                      'manifests', 'spr', 'debug', 'peerId', 'libstorageVersion'):
            raise CliError('protocol_error', 'expected_storage_result')
        return result

    def watch(self):
        return Watcher(self.argv('--human', 'watch', 'storage_module'), self.env)


class Watcher:
    """Drain both pipes and keep events received while waiting for startup."""

    HEADER = re.compile(r'^\[[^\]]+\] (\w+) :: (\w+)$')

    def __init__(self, argv, env):
        self.argv, self.env = argv, env
        self.events = deque()
        self.buffers = {}
        self.header = None
        self.started = False

    def __enter__(self):
        try:
            self.process = subprocess.Popen(self.argv, env=self.env, stdout=subprocess.PIPE,
                                            stderr=subprocess.PIPE)
        except OSError as exc:
            raise CliError('watcher_failed') from exc
        self.selector = selectors.DefaultSelector()
        for stream in (self.process.stdout, self.process.stderr):
            self.selector.register(stream, selectors.EVENT_READ)
            self.buffers[stream] = bytearray()
        return self

    def __exit__(self, *_):
        self.selector.close()
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=0.5)
            except subprocess.TimeoutExpired:
                self.process.kill()
        self.process.wait()
        self.process.stdout.close()
        self.process.stderr.close()

    def _line(self, stream, data):
        line = data.decode(errors='replace').strip()
        if stream is self.process.stderr:
            self.started |= line == "Watching events from 'storage_module'... (Ctrl+C to stop)"
        elif header := self.HEADER.fullmatch(line):
            self.header = header.groups()
        elif line.startswith('arg0:') and self.header:
            module, name = self.header
            self.header = None
            if name not in ('storageUploadDone', 'storageDownloadDone'):
                return
            try:
                payload = json.loads(line[5:].strip())
            except ValueError as exc:
                raise CliError('protocol_error') from exc
            if not isinstance(payload, dict):
                raise CliError('protocol_error')
            self.events.append(Event(module, name, payload))
            if len(self.events) > 256:
                raise CliError('protocol_error', 'event_queue_limit')

    def _poll(self, deadline):
        if not self.selector.get_map():
            raise CliError('watcher_failed')
        for key, _ in self.selector.select(max(0, deadline - time.monotonic())):
            stream = key.fileobj
            chunk = os.read(key.fd, 8192)
            if not chunk:
                self.selector.unregister(stream)
                continue
            buffer = self.buffers[stream]
            buffer.extend(chunk)
            while (end := buffer.find(b'\n')) >= 0:
                self._line(stream, bytes(buffer[:end]))
                del buffer[:end + 1]
            if len(buffer) > 65536:
                raise CliError('protocol_error', 'event_line_limit')

    def ready(self, deadline):
        while not self.started and time.monotonic() < deadline:
            self._poll(deadline)
        if not self.started:
            raise CliError('caller_deadline')

    def pending(self):
        self._poll(time.monotonic())
        return tuple(self.events)

    def receive(self, deadline):
        while not self.events and time.monotonic() < deadline:
            self._poll(deadline)
        return self.events.popleft() if self.events else None
