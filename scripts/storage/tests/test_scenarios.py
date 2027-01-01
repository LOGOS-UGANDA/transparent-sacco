import subprocess
import tempfile
import unittest
from pathlib import Path

from scripts.storage.retrieval import Result
from scripts.storage.scenarios import Lab, ScenarioError, exercise, run_case


class SimulatedLab:
    def __init__(self, root):
        self.root = root
        self.live = set()
        self.holders = set()
        self.trace = []
        self.closed = False
        self.offline_result = Result(outcome='cli_timeout', phase='dispatch', dispatch='unknown',
                                     deadline_source='cli')
        self.manifest_failure = True
        self.unexpected_peer = False

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.closed = True
        self.live.clear()

    def start(self, name, bootstrap=None):
        self.live.add(name)
        self.trace.append(('start', name, bootstrap))

    def stop(self, name):
        self.live.remove(name)
        self.trace.append(('stop', name))

    def check_offline(self, name):
        if name in self.live:
            raise ScenarioError('origin_still_running')

    def topology(self, name, peers):
        if name not in self.live or peers != self.live - {name} or self.unexpected_peer:
            raise ScenarioError('unexpected_topology')

    def has(self, name, _cid):
        return name in self.holders

    def upload(self, name, _fixture):
        self.holders.add(name)
        return 'confirmedcid'

    def retrieve(self, name, request):
        self.trace.append(('retrieve', name, request.local))
        if name == 'c' and not request.advertise:
            raise ScenarioError('alternate_not_serving')
        if not self.holders.intersection(self.live):
            return self.offline_result
        self.holders.add(name)
        return Result(outcome='verified')

    def observe_manifest_failure(self, name, cid):
        return self.manifest_failure

    def still_cold(self, name, cid):
        return not self.has(name, cid)


class ScenarioTests(unittest.TestCase):
    def lab(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        return SimulatedLab(Path(directory.name))

    def test_all_scenarios_upload_and_request_four_mib(self):
        for case in ('online', 'retained', 'cold-offline', 'alternate'):
            with self.subTest(case=case):
                lab = self.lab()
                original_upload = lab.upload
                original_retrieve = lab.retrieve

                def upload(name, fixture):
                    self.assertEqual(fixture.length, 4194304)
                    self.assertEqual(fixture.path.stat().st_size, 4194304)
                    return original_upload(name, fixture)

                def retrieve(name, request):
                    self.assertEqual(request.length, 4194304)
                    return original_retrieve(name, request)

                lab.upload, lab.retrieve = upload, retrieve
                self.assertTrue(exercise(lab, case).passed)

    def test_online_first_fetch_verifies_independent_path(self):
        lab = self.lab()
        self.assertEqual(exercise(lab, 'online').availability, 'independent_from_origin')

    def test_retained_restarts_receiver_and_requests_local(self):
        lab = self.lab()
        self.assertEqual(exercise(lab, 'retained').availability, 'retained_local')
        self.assertEqual(lab.trace[-4:], [('stop', 'a'), ('stop', 'b'), ('start', 'b', None),
                                          ('retrieve', 'b', True)])

    def test_three_nodes_start_cold_receiver_only_after_origin_shutdown(self):
        lab = self.lab()
        self.assertEqual(exercise(lab, 'alternate').availability, 'independent_from_alternate')
        self.assertLess(lab.trace.index(('stop', 'a')), lab.trace.index(('start', 'b', 'c')))

    def test_cold_offline_timeout_passes_only_with_manifest_evidence(self):
        lab = self.lab()
        verdict = exercise(lab, 'cold-offline')
        self.assertEqual((verdict.passed, verdict.availability), (True, 'unknown'))
        other = self.lab()
        other.manifest_failure = False
        self.assertFalse(exercise(other, 'cold-offline').passed)

    def test_unrelated_cold_failures_never_pass_even_with_manifest_evidence(self):
        for outcome, phase in [('invalid_input', 'validation'), ('receiver_not_ready', 'readiness'),
                               ('deadline_exceeded', 'watcher'), ('dispatch_failed', 'dispatch'),
                               ('completion_failed', 'completion'), ('integrity_mismatch', 'integrity')]:
            with self.subTest(outcome=outcome):
                lab = self.lab()
                lab.offline_result = Result(outcome=outcome, phase=phase, deadline_source='caller')
                self.assertFalse(exercise(lab, 'cold-offline').passed)

    def test_peer_gate_prevents_retrieval_and_failure_still_cleans_up(self):
        lab = self.lab()
        lab.unexpected_peer = True
        verdict = run_case(lab, 'online')
        self.assertFalse(verdict.passed)
        self.assertTrue(lab.closed)
        self.assertFalse(any(step[0] == 'retrieve' for step in lab.trace))


    def test_cleanup_checks_remaining_nodes_after_listener_probe_timeout(self):
        lab = Lab(self.lab().root, Path('/unused'))
        lab.tmp = lab.root/'temporary'
        for node in ('a', 'b'):
            (lab.root/node).mkdir()
            (lab.tmp/node/'meta').mkdir(parents=True)
        lab.attempted.update(('a', 'b'))
        lab.active.update(('a', 'b'))
        stopped = []
        lab.stop = stopped.append

        def check_offline(node):
            if node == 'b':
                raise subprocess.TimeoutExpired('ss', 5)

        lab.check_offline = check_offline
        with self.assertRaisesRegex(ScenarioError, 'cleanup_failed:b'):
            lab.__exit__(None, None, None)
        self.assertEqual(stopped, ['b', 'a'])
        self.assertTrue(lab.tmp.exists())

    def test_user_namespace_proc1_denial_uses_launcher_reference(self):
        from unittest.mock import patch
        from scripts.storage.scenarios import check_isolation

        def link(path):
            if path == '/proc/1/ns/net':
                raise PermissionError
            return 'net:[200]'

        addresses = '[{"ifname":"lo","flags":["UP"],"addr_info":[{"local":"127.0.0.1"}]}]'
        with patch('os.readlink', side_effect=link), patch('os.environ', {
                'SACCO_PARENT_NETNS': 'net:[100]'}), patch(
                    'subprocess.check_output', side_effect=[addresses, '[]', '[]']):
            check_isolation()

    def test_equal_launcher_namespace_is_rejected_when_proc1_is_inaccessible(self):
        from unittest.mock import patch
        from scripts.storage.scenarios import check_isolation

        with patch('os.readlink', side_effect=['net:[200]', PermissionError()]), patch(
                'os.environ', {'SACCO_PARENT_NETNS': 'net:[200]'}):
            with self.assertRaisesRegex(ScenarioError, 'private_network_namespace_required'):
                check_isolation()

    def test_missing_or_dead_daemon_state_does_not_leave_owned_child(self):
        import json
        import os
        import sys
        from types import SimpleNamespace

        for dead_daemon_state in (False, True):
            with self.subTest(dead_daemon_state=dead_daemon_state):
                root = self.lab().root
                lab = Lab(root, Path('/unused'))
                session = root/'sessions'
                (session/'daemon').mkdir(parents=True)
                lab.nodes['b'] = SimpleNamespace(session=session)
                lab.launch_tokens = {'b': 'owned-launch'}
                env = dict(os.environ, LOGOSCTL_CONFIG_DIR=str(session),
                           SACCO_LAB_LAUNCH_TOKEN='owned-launch')
                unrelated = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(60)'],
                                             env=dict(env, SACCO_LAB_LAUNCH_TOKEN='other-launch'))
                child = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(60)'], env=env)

                def reap(process):
                    if process.poll() is None:
                        process.kill()
                    process.wait(timeout=3)

                self.addCleanup(reap, child)
                self.addCleanup(reap, unrelated)
                if dead_daemon_state:
                    dead = subprocess.Popen([sys.executable, '-c', 'pass'])
                    dead.wait(timeout=3)
                    (session/'daemon/state.json').write_text(json.dumps(
                        {'pid': dead.pid, 'instance_id': 'gone'}))
                from scripts.storage.scenarios import wait_until
                import time
                wait_until(lambda: lab._process_identity('b', child.pid) is not None,
                           time.monotonic() + 3, 'test_helper_not_ready')
                self.assertEqual(set(lab._owned_processes('b')), {child.pid})
                lab.stop('b')
                self.assertIsNotNone(child.wait(timeout=3))
                self.assertIsNone(unrelated.poll())

    def test_pid_identity_change_after_open_prevents_signalling(self):
        import signal
        from unittest.mock import patch

        lab = Lab(self.lab().root, Path('/unused'))
        with patch('os.pidfd_open', return_value=42), patch('os.close') as close, patch.object(
                lab, '_process_identity', return_value=202, create=True), patch(
                    'signal.pidfd_send_signal') as send:
            self.assertFalse(lab._signal_owned('b', 321, 201, signal.SIGTERM))
        send.assert_not_called()
        close.assert_called_once_with(42)

    def test_failed_tmpfs_preflight_allocates_no_temp_root(self):
        from unittest.mock import patch

        lab = Lab(self.lab().root/'fresh', Path('/unused'))
        unsuitable = '1 0 0:1 / / rw - ext4 /dev/test rw\n'
        with patch.object(Path, 'read_text', return_value=unsuitable), patch(
                'tempfile.mkdtemp', return_value='/tmp/unallocated') as allocate:
            with self.assertRaisesRegex(ScenarioError, 'tmpfs_required'):
                lab.__enter__()
        allocate.assert_not_called()

    def test_mount_inspection_failure_allocates_no_temp_root(self):
        from unittest.mock import patch

        lab = Lab(self.lab().root/'fresh', Path('/unused'))
        with patch.object(Path, 'read_text', side_effect=OSError), patch(
                'tempfile.mkdtemp', return_value='/tmp/unallocated') as allocate:
            with self.assertRaises(OSError):
                lab.__enter__()
        allocate.assert_not_called()

    def test_preflight_records_comparison_source_addresses_and_routes(self):
        from unittest.mock import patch
        from scripts.storage.scenarios import check_isolation

        addresses = '[{"ifname":"lo","flags":["UP"],"addr_info":[{"local":"127.0.0.1"}]}]'
        with patch('os.readlink', side_effect=['net:[200]', PermissionError()]), patch(
                'os.environ', {'SACCO_PARENT_NETNS': 'net:[100]'}), patch(
                    'subprocess.check_output', side_effect=[addresses, '[]', '[]']):
            self.assertEqual(check_isolation(), {
                'network_namespace': 'net:[200]', 'reference_namespace': 'net:[100]',
                'reference_source': 'trusted_launcher', 'interfaces': ['lo'],
                'loopback_addresses': ['127.0.0.1'], 'ipv4_routes': [], 'ipv6_routes': [],
            })

    def test_runner_saves_preflight_evidence_before_any_case(self):
        import json
        from unittest.mock import patch
        from scripts.storage.scenarios import Verdict, main

        root = self.lab().root/'fresh'
        observed = {'network_namespace': 'net:[200]', 'reference_source': 'trusted_launcher'}

        def first_case(lab, name):
            evidence = json.loads((root/'preflight.json').read_text())
            self.assertEqual(evidence['isolation'], observed)
            self.assertTrue(evidence['checked_sha256']['AppRun'])
            return Verdict(True, 'unknown', 'simulated')

        with patch('scripts.storage.scenarios.check_isolation', return_value=observed), patch(
                'scripts.storage.scenarios.check_bundle'), patch('os.umask'), patch(
                    'scripts.storage.scenarios.run_case', side_effect=first_case):
            self.assertEqual(main(['--runtime-dir', '/unused', '--lab-root', str(root),
                                   '--scenario', 'online']), 0)
