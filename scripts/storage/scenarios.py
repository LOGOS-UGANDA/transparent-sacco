"""Opt-in standalone Storage scenarios. Run only in a fresh loopback namespace."""

import argparse
import ipaddress
import json
import os
import re
import shutil
import signal
import subprocess
import tempfile
import time
import uuid
from dataclasses import dataclass
from hashlib import file_digest
from pathlib import Path

from .fixtures import make_fixture
from .logosctl import CliError, LogosCli
from .retrieval import Receiver, Request, matching_terminal, private_directory, retrieve


CASES = ('online', 'retained', 'cold-offline', 'alternate')
PORT = {'a': 18431, 'b': 18432, 'c': 18433}
MODULE = 'usr/modules-pkg/storage_module/'
BUNDLE_HASHES = {
    'AppRun': '56a2e8334c387acbee79e1b609dd1be197bd7a3a051be8ef230c343f57fd1c60',
    'usr/bin/logos_host': 'ac53f5cfe91e1133b593a9dac6a3e1f54f9cb1753cca04a24f42502aff4ccb3f',
    'usr/bin/logosctl': '05b6f91089a561bf258e0345340005e1e0a92d71e1bee8da43e0f63c3f7b6daa',
    MODULE+'manifest.json': 'c4597db6821b3dd5f411d4cb1e438a4573c93dc51d9eaeac6f316116441c0902',
    MODULE+'storage_module_plugin.so': '649346533175c0e3aa4876ce8578a0ccf028ced1874d9cbca321123bf0ba5645',
    MODULE+'libstorage.so': '84aee0e7699b1040f872a5a1b3f03dcc536e977743ea5de1610707dc6ce3ca9f',
}


class ScenarioError(Exception):
    pass


def require(condition, reason):
    if not condition:
        raise ScenarioError(reason)


@dataclass(frozen=True)
class Verdict:
    passed: bool
    availability: str
    outcome: str


def exercise(lab, case):
    """Establish the topology, then judge integrity and availability separately."""
    fixture = make_fixture(lab.root, case, 4 * 1024 * 1024)
    lab.start('a')
    lab.topology('a', set())
    cid = lab.upload('a', fixture)
    require(lab.has('a', cid), 'origin_missing_fixture')

    def fetch(name, *, local=False, advertise=False):
        return lab.retrieve(name, Request(cid, fixture.sha256, fixture.length, 25,
                                          local=local, reference=fixture.path, advertise=advertise))

    if case == 'cold-offline':
        lab.stop('a')
        lab.check_offline('a')
        lab.start('b')
        lab.topology('b', set())
        require(lab.still_cold('b', cid), 'receiver_not_cold')
        result = fetch('b')
        permitted_timeout = (
            result.outcome == 'cli_timeout' and result.phase == 'dispatch'
            and result.deadline_source == 'cli' and result.dispatch == 'unknown'
        ) or (
            result.outcome == 'deadline_exceeded' and result.phase == 'completion'
            and result.deadline_source == 'caller' and result.dispatch == 'accepted'
            and result.completion in ('unobserved', 'failure_after_deadline')
        )
        manifest_failure = permitted_timeout and lab.observe_manifest_failure('b', cid)
        lab.topology('b', set())
        lab.check_offline('a')
        passed = manifest_failure and result.output is None and lab.still_cold('b', cid)
        outcome = 'bounded_manifest_failure' if passed else f'cold_unqualified:{result.outcome}'
        return Verdict(passed, 'unknown', outcome)

    if case == 'alternate':
        lab.start('c', 'a')
        lab.topology('c', {'a'})
        lab.topology('a', {'c'})
        require(lab.still_cold('c', cid), 'alternate_not_cold')
        require(fetch('c', advertise=True).outcome == 'verified', 'alternate_prime_failed')
        require(lab.has('c', cid), 'alternate_missing_fixture')
        lab.stop('a')
        lab.check_offline('a')
        lab.start('b', 'c')
        peer = 'c'
    else:
        lab.start('b', 'a')
        peer = 'a'

    lab.topology('b', {peer})
    lab.topology(peer, {'b'})
    require(lab.still_cold('b', cid), 'receiver_not_cold')
    result = fetch('b')
    lab.topology('b', {peer})
    lab.topology(peer, {'b'})
    if case == 'alternate':
        lab.check_offline('a')
    if result.outcome != 'verified':
        return Verdict(False, 'unknown', result.outcome)
    require(lab.has('b', cid), 'receiver_missing_verified_fixture')
    if case == 'retained':
        lab.stop('a')
        lab.check_offline('a')
        lab.stop('b')
        lab.start('b')
        lab.topology('b', set())
        require(lab.has('b', cid), 'receiver_missing_retained_fixture')
        result = fetch('b', local=True)
        lab.check_offline('a')
        lab.topology('b', set())
        return Verdict(result.outcome == 'verified',
                       'retained_local' if result.outcome == 'verified' else 'unknown',
                       result.outcome)
    return Verdict(True, 'independent_from_alternate' if peer == 'c'
                   else 'independent_from_origin', 'verified')


def run_case(lab, case):
    try:
        with lab:
            return exercise(lab, case)
    except (ScenarioError, CliError, OSError, ValueError, subprocess.SubprocessError) as exc:
        reason = exc.kind if isinstance(exc, CliError) else (
            str(exc) if isinstance(exc, ScenarioError) else type(exc).__name__)
        return Verdict(False, 'unknown', reason)


def check_isolation():
    def ip(*args):
        return json.loads(subprocess.check_output(['ip', '-j', *args], timeout=5))

    current = os.readlink('/proc/self/ns/net')
    source = 'pid_1'
    try:
        reference = os.readlink('/proc/1/ns/net')
    except PermissionError:
        # An unprivileged user namespace may hide the host PID 1 link.
        reference = os.environ.get('SACCO_PARENT_NETNS', '')
        source = 'trusted_launcher'
    require(re.fullmatch(r'net:\[\d+\]', reference) and current != reference,
            'private_network_namespace_required')
    addresses = ip('address', 'show')
    require(len(addresses) == 1 and addresses[0]['ifname'] == 'lo'
            and 'UP' in addresses[0]['flags']
            and all(ipaddress.ip_address(a['local']).is_loopback for a in addresses[0]['addr_info']),
            'loopback_only_required')
    ipv4, ipv6 = ip('-4', 'route', 'show'), ip('-6', 'route', 'show')
    require(not ipv4 and not ipv6, 'unexpected_route')
    return {'network_namespace': current, 'reference_namespace': reference,
            'reference_source': source, 'interfaces': ['lo'],
            'loopback_addresses': [entry['local'] for entry in addresses[0]['addr_info']],
            'ipv4_routes': ipv4, 'ipv6_routes': ipv6}


def check_bundle(appdir):
    for name, expected in BUNDLE_HASHES.items():
        with (appdir/name).open('rb') as binary:
            require(file_digest(binary, 'sha256').hexdigest() == expected, 'runtime_pin_mismatch')
    require(not os.path.lexists(appdir/'usr/modules-pkg/package_downloader')
            and not os.path.lexists(appdir/'usr/modules/package_downloader'),
            'package_downloader_must_be_outside_discovery')


def wait_until(predicate, deadline, reason):
    while time.monotonic() < deadline:
        if predicate():
            return
        time.sleep(.05)
    raise ScenarioError(reason)


class Lab:
    def __init__(self, root, appdir):
        self.root, self.appdir = root, appdir
        self.nodes = {}
        self.active = set()
        self.attempted = set()
        self.manifest_offsets = {}
        self.generations = {}
        self.launch_tokens = {}
        self.daemon_identities = {}

    def __enter__(self):
        # Check the backing mount before allocating a temporary directory.
        temporary_parent = Path('/tmp').resolve()
        mounts = Path('/proc/self/mountinfo').read_text().splitlines()
        mount = max((line for line in mounts
                     if Path(line.split()[4]) in (temporary_parent, *temporary_parent.parents)),
                    key=lambda line: len(line.split()[4]), default='')
        require(mount and mount.split(' - ', 1)[1].split()[0] == 'tmpfs', 'tmpfs_required')
        self.root.mkdir(mode=0o700)
        require(private_directory(self.root), 'lab_not_private')
        self.tmp = Path(tempfile.mkdtemp(prefix='lgs-a-', dir=temporary_parent))
        return self

    def record(self, event, **values):
        with (self.root/'evidence.jsonl').open('a') as output:
            output.write(json.dumps({'event': event, **values})+'\n')

    def _process_identity(self, name, pid):
        """Return birth ticks only for a live process carrying this launch's markers."""
        token = self.launch_tokens.get(name)
        if not token:
            return None
        process = Path('/proc')/str(pid)
        try:
            if os.readlink(process/'ns/net') != os.readlink('/proc/self/ns/net'):
                return None
            # The command name can contain spaces or parentheses.
            fields = (process/'stat').read_text().rsplit(') ', 1)[1].split()
            if fields[0] in ('Z', 'X'):
                return None
            environment = (process/'environ').read_bytes().split(b'\0')
            if (os.fsencode(f'LOGOSCTL_CONFIG_DIR={self.nodes[name].session}') not in environment
                    or os.fsencode(f'SACCO_LAB_LAUNCH_TOKEN={token}') not in environment):
                return None
            return int(fields[19])  # /proc/PID/stat field 22
        except (FileNotFoundError, ProcessLookupError, PermissionError, IndexError, ValueError):
            return None

    def _owned_processes(self, name):
        owned = {}
        for process in Path('/proc').iterdir():
            if process.name.isdecimal() and int(process.name) != os.getpid():
                pid = int(process.name)
                identity = self._process_identity(name, pid)
                if identity is not None:
                    owned[pid] = identity
        return owned

    def _signal_owned(self, name, pid, identity, sig):
        # Open first, then re-check the live identity. The descriptor cannot
        # signal a replacement process if the checked PID exits afterward.
        try:
            fd = os.pidfd_open(pid)
        except ProcessLookupError:
            return False
        try:
            if self._process_identity(name, pid) != identity:
                return False
            signal.pidfd_send_signal(fd, sig)
            return True
        except ProcessLookupError:
            return False
        finally:
            os.close(fd)

    def _terminate_survivors(self, name, reason):
        for sig in (signal.SIGTERM, signal.SIGKILL):
            survivors = self._owned_processes(name)
            if not survivors:
                return
            signalled = [pid for pid, identity in survivors.items()
                         if self._signal_owned(name, pid, identity, sig)]
            self.record('cleanup_signal', node=name, reason=reason,
                        signal=sig.name, signalled_pids=signalled)
            deadline = time.monotonic() + 2
            while self._owned_processes(name) and time.monotonic() < deadline:
                time.sleep(.05)
        remaining = sorted(self._owned_processes(name))
        if remaining:
            self.record('cleanup_survivors', node=name, pids=remaining)
            raise ScenarioError('daemon_still_running')

    def __exit__(self, *_):
        failures = []
        for name in sorted(self.attempted, reverse=True):
            try:
                if name in self.active or self._owned_processes(name):
                    self.stop(name)
                self.check_offline(name)
                meta = self.tmp/name/'meta'
                shutil.copytree(meta, self.root/name/'metadata-snapshot')
                self.record('cleanup', node=name, processes_remaining=0)
            except (ScenarioError, CliError, OSError, subprocess.SubprocessError):
                failures.append(name)
        if not failures:
            shutil.rmtree(self.tmp)
        else:
            raise ScenarioError('cleanup_failed:' + ','.join(failures))

    def _prepare(self, name):
        node, temporary = self.root/name, self.tmp/name
        node.mkdir(mode=0o700)
        temporary.mkdir(mode=0o700)
        for directory in ('home', 'config', 'sessions', 'cache', 'data', 'runtime', 'xdg-data'):
            (node/directory).mkdir(mode=0o700)
        (temporary/'meta').mkdir(mode=0o700)
        (node/'data/meta').symlink_to(temporary/'meta', target_is_directory=True)
        env = {'PATH': '/usr/bin:/bin:/usr/sbin:/sbin', 'LANG': 'C.UTF-8',
               'HOME': str(node/'home'), 'TMPDIR': str(temporary),
               'XDG_CONFIG_HOME': str(node/'config'), 'XDG_DATA_HOME': str(node/'xdg-data'),
               'XDG_CACHE_HOME': str(node/'cache'), 'XDG_RUNTIME_DIR': str(node/'runtime'),
               'LOGOSCTL_CONFIG_DIR': str(node/'sessions')}
        self.nodes[name] = LogosCli((str(self.appdir/'AppRun'),), node/'sessions', env)

    def call(self, name, method, *args, deadline=None):
        return self.nodes[name].call(method, *args, deadline=deadline or time.monotonic() + 5)

    def start(self, name, bootstrap=None):
        if name not in self.nodes:
            self._prepare(name)
        self.check_offline(name)
        check_isolation()
        node, cli = self.root/name, self.nodes[name]
        records = [] if bootstrap is None else [self.call(bootstrap, 'spr')]
        require(all(isinstance(record, str) and record.startswith('spr:') for record in records),
                'invalid_bootstrap_record')
        config = node/'storage.json'
        config.write_text(json.dumps({
            'log-level': 'INFO', 'log-file': str(node/'storage.log'), 'data-dir': str(node/'data'),
            'listen-ip': '127.0.0.1', 'listen-port': PORT[name], 'nat': 'extip:127.0.0.1',
            'mix-enabled': False, 'metrics': False, 'bootstrap-node': records,
            'no-bootstrap-node': not records,
        }))
        self.attempted.add(name)
        self.launch_tokens[name] = uuid.uuid4().hex
        cli.env['SACCO_LAB_LAUNCH_TOKEN'] = self.launch_tokens[name]
        self.daemon_identities.pop(name, None)
        deadline = time.monotonic() + 40
        start = cli.run('daemon', 'start', '--detach', deadline=deadline)
        require(start.returncode == 0, 'daemon_start_failed')
        wait_until((cli.session/'client/config.yaml').is_file, deadline, 'client_config_missing')
        receiver = self.receiver(name)
        require(receiver.instance_id != self.generations.get(name), 'daemon_instance_reused')
        birth = self._process_identity(name, receiver.pid)
        require(birth is not None, 'daemon_not_owned')
        self.daemon_identities[name] = (receiver, birth)
        self.generations[name] = receiver.instance_id
        version = cli.run('--version', deadline=deadline)
        require(version.returncode == 0 and 'logosctl version 0.3.2' in version.stdout
                and '7548f41ae189917d58c37f0fb6d3a2700b99f59b' in version.stdout, 'cli_pin_mismatch')
        ready = cli.request('module', 'ls', '--loaded', deadline=deadline)
        require(isinstance(ready, list) and not any(
            item.get('name') in ('storage_module', 'package_downloader') for item in ready),
            'unexpected_autoload')
        loaded = cli.request('module', 'load', 'storage_module', deadline=deadline)
        require(loaded.get('status') == 'ok' and loaded.get('version') == '3.0.2',
                'storage_module_load_failed')
        require(self.call(name, 'init', '@'+str(config), deadline=deadline) is True, 'storage_init_failed')
        require(self.call(name, 'start', deadline=deadline) is True, 'storage_start_failed')
        wait_until(lambda: self.call(name, 'isRunning', deadline=deadline) is True,
                   deadline, 'storage_not_ready')
        require(self.call(name, 'moduleVersion', deadline=deadline) == '3.0.2'
                and self.call(name, 'libstorageVersion', deadline=deadline) == '0.5.3-56854f4e',
                'live_storage_pin_mismatch')
        receiver.check()
        self.active.add(name)
        self.record('ready', node=name, pid=receiver.pid, instance_id=receiver.instance_id,
                    cli='0.3.2', module='3.0.2', backend='0.5.3-56854f4e')

    def receiver(self, name):
        cli = self.nodes[name]
        try:
            state = json.loads((cli.session/'daemon/state.json').read_text())
            pid, instance = state['pid'], state['instance_id']
        except (OSError, ValueError, TypeError, KeyError) as exc:
            raise ScenarioError('daemon_identity_missing') from exc
        require(type(pid) is int and pid in self._owned_processes(name)
                and isinstance(instance, str) and bool(instance), 'daemon_not_owned')
        return Receiver(cli.session, instance, pid)

    def stop(self, name):
        try:
            receiver = self.receiver(name)
            known = self.daemon_identities.get(name)
            if known is not None:
                require(known == (receiver, self._process_identity(name, receiver.pid)),
                        'daemon_identity_changed')
            reply = self.nodes[name].request('daemon', 'stop', deadline=time.monotonic() + 6)
            require(isinstance(reply, dict) and reply.get('status') == 'ok', 'daemon_shutdown_rejected')
            wait_until(lambda: not self._owned_processes(name),
                       time.monotonic() + 8, 'daemon_still_running')
        except (ScenarioError, CliError, OSError, subprocess.SubprocessError) as exc:
            reason = exc.kind if isinstance(exc, CliError) else str(exc)
            self._terminate_survivors(name, reason)
        self.active.discard(name)

    def check_offline(self, name):
        if name in self.nodes:
            require(not self._owned_processes(name), 'node_still_running')
        listeners = subprocess.check_output(['ss', '-H', '-lnt'], text=True, timeout=5)
        require(not re.search(rf'127\.0\.0\.1:{PORT[name]}\s', listeners), 'listener_still_running')

    def topology(self, name, peers):
        check_isolation()
        self.receiver(name)
        deadline = time.monotonic() + 8
        expected = {self.call(peer, 'peerId', deadline=deadline) for peer in peers}

        def connected():
            require(self.call(name, 'isRunning', deadline=deadline) is True, 'storage_not_ready')
            state = self.call(name, 'debug', deadline=deadline)
            require(state['addrs'] == [f'/ip4/127.0.0.1/tcp/{PORT[name]}'], 'unexpected_listeners')
            require(state['id'] not in expected and len(expected) == len(peers), 'duplicate_peer_identity')
            actual = state['connections']
            require(all(p['peerId'] in expected and p['direct'] is True for p in actual),
                    'unexpected_peer')
            return {p['peerId'] for p in actual} == expected
        wait_until(connected, deadline, 'peer_readiness_deadline')
        self.record('topology', node=name, direct_peers=sorted(peers))

    def has(self, name, cid):
        value = self.call(name, 'exists', 'str:'+cid)
        require(type(value) is bool, 'invalid_exists_result')
        self.record('exists', node=name, cid=cid, present=value)
        return value

    def still_cold(self, name, cid):
        return not self.has(name, cid) and not any(
            item['cid'] == cid for item in self.call(name, 'manifests'))

    def upload(self, name, fixture):
        cli = self.nodes[name]
        deadline = time.monotonic() + 35
        with cli.watch() as watcher:
            watcher.ready(deadline)
            session = self.call(name, 'uploadUrl', str(fixture.path), '65536', 'true', deadline=deadline)
            require(isinstance(session, str) and bool(session), 'missing_upload_session')
            terminal = matching_terminal(watcher, session, deadline, time.monotonic,
                                         event_name='storageUploadDone')
        require(terminal and terminal['success'] and isinstance(terminal.get('cid'), str)
                and bool(terminal['cid']), 'upload_not_confirmed')
        self.record('upload_confirmed', node=name, cid=terminal['cid'],
                    length=fixture.length, sha256=fixture.sha256)
        return terminal['cid']

    def retrieve(self, name, request):
        log = self.nodes[name].session/'logs/daemon.log'
        self.manifest_offsets[name] = log.stat().st_size
        result = retrieve(request, self.receiver(name), self.nodes[name], self.root)
        # Record normalized evidence and keep standalone daemon logs private.
        evidence = {k: v for k, v in vars(result).items() if k != 'output'}
        self.record('retrieval', receiver=name, cid=request.cid, **evidence)
        return result

    def observe_manifest_failure(self, name, cid):
        path = self.nodes[name].session/'logs/daemon.log'
        deadline = time.monotonic() + 12
        with path.open('rb') as log:
            log.seek(self.manifest_offsets[name])
            pending = b''
            needle = f'Failed to fetch manifest {cid} after '.encode()
            while time.monotonic() < deadline:
                pending += log.read(65536)
                lines = pending.split(b'\n')
                pending = lines.pop()
                if any(needle in line and b"Key doesn't exist" in line for line in lines):
                    self.record('manifest_missing', node=name, cid=cid)
                    return True
                if len(pending) > 65536:
                    return False
                time.sleep(.05)
        return False


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--runtime-dir', type=Path, required=True)
    parser.add_argument('--lab-root', type=Path, required=True)
    parser.add_argument('--scenario', choices=(*CASES, 'all'), default='all')
    args = parser.parse_args(argv)
    runtime, root = args.runtime_dir.resolve(), args.lab_root.resolve()
    try:
        require(not os.path.lexists(args.lab_root) and not root.is_relative_to(
            Path(__file__).resolve().parents[2]), 'fresh_external_lab_required')
        isolation = check_isolation()
        check_bundle(runtime)
        require(hasattr(os, 'pidfd_open') and hasattr(signal, 'pidfd_send_signal'),
                'pidfd_support_required')
        os.close(os.pidfd_open(os.getpid()))
        os.umask(0o077)
        root.mkdir(mode=0o700)
        (root/'preflight.json').write_text(json.dumps({
            'isolation': isolation, 'checked_sha256': BUNDLE_HASHES, 'pidfd_available': True,
        }, indent=2) + '\n')
        cases = CASES if args.scenario == 'all' else (args.scenario,)
        for case in cases:
            verdict = run_case(Lab(root/case, runtime), case)
            print(json.dumps({'scenario': case, **vars(verdict)}), flush=True)
            if not verdict.passed:
                return 1
        return 0
    except (ScenarioError, OSError, ValueError, subprocess.SubprocessError) as exc:
        parser.exit(2, f'Preflight failed: {exc}\n')


if __name__ == '__main__':
    raise SystemExit(main())
