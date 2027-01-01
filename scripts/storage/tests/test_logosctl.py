import json
import sys
import tempfile
import time
import unittest
from pathlib import Path

from scripts.storage.logosctl import CliError, LogosCli, Watcher


class AdapterTests(unittest.TestCase):
    def stub(self, source):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        path = Path(directory.name) / 'cli.py'
        path.write_text(source)
        return LogosCli((sys.executable, str(path)), Path(directory.name), {})

    def test_module_rejection_is_not_command_success(self):
        cli = self.stub('print(\'{"status":"ok","module":"storage_module","method":"downloadToUrl",'
                        '"result":{"success":false,"value":null,"error":"Failed to start download."}}\')')
        with self.assertRaises(CliError) as error:
            cli.call('downloadToUrl', deadline=time.monotonic() + 3)
        self.assertEqual(error.exception.kind, 'method_rejected')

    def test_no_daemon_and_explicit_cli_timeout_are_distinct(self):
        for code, nested, expected in [('NO_DAEMON', {}, 'receiver_unavailable'),
                                       ('METHOD_FAILED', {'code': 'timeout'}, 'cli_timeout')]:
            payload = json.dumps({'status': 'error', 'code': code, 'error': nested})
            cli = self.stub(f'print({payload!r}); raise SystemExit(2)')
            with self.subTest(code=code), self.assertRaises(CliError) as error:
                cli.call('downloadToUrl', deadline=time.monotonic() + 3)
            self.assertEqual(error.exception.kind, expected)

    def test_zero_byte_deadline_and_wrong_reply_are_rejected(self):
        cli = self.stub('print(\'{"status":"ok","module":"unrelated","method":"isRunning","result":true}\')')
        with self.assertRaises(CliError) as error:
            cli.call('isRunning', deadline=time.monotonic() + 3)
        self.assertEqual(error.exception.kind, 'protocol_error')
        with self.assertRaises(CliError) as error:
            cli.call('isRunning', deadline=time.monotonic() - 1)
        self.assertEqual(error.exception.kind, 'caller_deadline')

    def test_watcher_buffers_stdout_and_requires_readiness(self):
        source = """import sys, time
print('[01:02:03] storage_module :: storageDownloadDone', flush=True)
print('  arg0: {"sessionId":"test","success":true}', flush=True)
print("Watching events from 'storage_module'... (Ctrl+C to stop)", file=sys.stderr, flush=True)
time.sleep(10)
"""
        with Watcher((sys.executable, '-u', '-c', source), None) as watcher:
            watcher.ready(time.monotonic() + 3)
            self.assertEqual(watcher.receive(time.monotonic() + 3).payload,
                             {'sessionId': 'test', 'success': True})
        self.assertIsNotNone(watcher.process.returncode)

    def test_watcher_exit_without_readiness_is_failure(self):
        with Watcher((sys.executable, '-c', 'pass'), None) as watcher:
            with self.assertRaises(CliError) as error:
                watcher.ready(time.monotonic() + 3)
            self.assertEqual(error.exception.kind, 'watcher_failed')

    def test_error_with_generic_timeout_text_is_not_explicit_timeout(self):
        cli = self.stub('print(\'{"status":"error","code":"METHOD_FAILED","message":"timeout"}\')')
        with self.assertRaises(CliError) as error:
            cli.call('downloadToUrl', deadline=time.monotonic() + 3)
        self.assertEqual(error.exception.kind, 'cli_error')

    def test_unrecognized_error_shape_fails_without_attribute_error(self):
        cli = self.stub('print(\'{"daemon":null}\'); raise SystemExit(1)')
        with self.assertRaises(CliError) as error:
            cli.request('daemon', 'status', deadline=time.monotonic() + 3)
        self.assertEqual(error.exception.kind, 'transport_error')

    def test_scalar_cancel_reply_cannot_be_mistaken_for_acknowledgement(self):
        cli = self.stub('print(\'{"status":"ok","module":"storage_module","method":"downloadCancel",'
                        '"result":false}\')')
        with self.assertRaises(CliError) as error:
            cli.call('downloadCancel', deadline=time.monotonic() + 3)
        self.assertEqual(error.exception.kind, 'protocol_error')
