import hashlib
import json
import tempfile
import unittest
from pathlib import Path

from scripts.storage.logosctl import CliError, Event
from scripts.storage.retrieval import Request, Receiver, retrieve


def terminal(cid='cid', success=True):
    return Event('storage_module', 'storageDownloadDone', {'sessionId': cid, 'success': success})


class ScriptedCli:
    def __init__(self, session):
        self.session = session
        self.now = 0.0
        self.events = [terminal()]
        self.early = []
        self.calls = []
        self.cancel_events = []
        self.write = b'abc'
        self.dispatch_error = None
        self.on_dispatch = lambda: None

    def clock(self):
        return self.now

    def request(self, *args, deadline):
        return {'daemon': {'pid': 12, 'status': 'running'}}

    def watch(self):
        return self

    def __enter__(self):
        return self

    def __exit__(self, *_):
        return None

    def ready(self, deadline):
        pass

    def pending(self):
        return list(self.early)

    def receive(self, deadline):
        if self.events:
            return self.events.pop(0)
        self.now = max(self.now, deadline)
        return None

    def call(self, method, *args, deadline):
        self.calls.append(method)
        if method == 'isRunning':
            return True
        if method == 'downloadCancel':
            self.events.extend(self.cancel_events)
            return None
        self.on_dispatch()
        if self.dispatch_error:
            raise CliError(self.dispatch_error)
        if self.write is not None:
            Path(args[1]).write_bytes(self.write)
        return args[0].removeprefix('str:')


class VerifierTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        session = self.root / 'session'
        session.mkdir(mode=0o700)
        (session/'daemon').mkdir()
        self.state = session/'daemon/state.json'
        self.set_instance('first')
        self.receiver = Receiver(session, 'first', 12)
        self.cli = ScriptedCli(session)

    def set_instance(self, generation):
        self.state.write_text(json.dumps({'instance_id': generation, 'pid': 12}))

    def fetch(self, digest=None, length=3, receiver=None, cid='cid'):
        request = Request(cid, digest or hashlib.sha256(b'abc').hexdigest(), length, 2)
        return retrieve(request, receiver or self.receiver, self.cli, self.root, clock=self.cli.clock)

    def test_early_matching_event_and_identical_duplicate_can_verify(self):
        self.cli.events = [terminal('other'), terminal(), terminal()]
        result = self.fetch()
        self.assertEqual(result.outcome, 'verified')
        self.assertEqual(result.output.read_bytes(), b'abc')

    def test_conflicting_terminal_fails_closed(self):
        self.cli.events = [terminal(), terminal(success=False)]
        self.assertEqual(self.fetch().outcome, 'completion_conflict')

    def test_wrong_expected_payload_is_not_published(self):
        result = self.fetch(digest='0'*64)
        self.assertEqual(result.outcome, 'integrity_mismatch')
        self.assertIsNone(result.output)

    def test_completion_without_file_is_not_verified(self):
        self.cli.write = None
        self.assertEqual(self.fetch().outcome, 'output_invalid')

    def test_unknown_dispatch_blocks_reuse_across_invocations(self):
        self.cli.dispatch_error = 'cli_timeout'
        result = self.fetch()
        self.assertEqual((result.outcome, result.dispatch, result.cancellation),
                         ('cli_timeout', 'unknown', 'not_requested'))
        self.assertEqual(self.fetch().outcome, 'receiver_reserved')
        self.assertEqual(self.cli.calls.count('downloadToUrl'), 1)

    def test_new_receiver_instance_can_reuse_cid(self):
        self.assertEqual(self.fetch().outcome, 'verified')
        self.set_instance('second')
        self.cli.events = [terminal()]
        self.assertEqual(self.fetch(receiver=Receiver(self.receiver.session, 'second', 12)).outcome,
                         'verified')

    def test_receiver_change_during_dispatch_blocks_completion(self):
        self.cli.on_dispatch = lambda: self.set_instance('unexpected')
        result = self.fetch()
        self.assertEqual(result.outcome, 'receiver_changed')
        self.assertIsNone(result.output)

    def test_exclusive_session_lock_prevents_nested_dispatch(self):
        nested = []
        self.cli.on_dispatch = lambda: nested.append(self.fetch(cid='other').outcome)
        self.assertEqual(self.fetch().outcome, 'verified')
        self.assertEqual(nested, ['receiver_busy'])
        self.assertEqual(self.cli.calls.count('downloadToUrl'), 1)

    def test_timeout_and_cancel_ack_with_generic_failure_stay_distinct(self):
        self.cli.events = []
        self.cli.cancel_events = [terminal(success=False)]
        result = self.fetch()
        self.assertEqual((result.outcome, result.deadline_source, result.cancellation,
                          result.completion), ('deadline_exceeded', 'caller', 'acknowledged',
                                               'failure_after_deadline'))
        self.assertIsNone(result.output)

    def test_late_success_does_not_publish(self):
        self.cli.events = []
        self.cli.cancel_events = [terminal()]
        result = self.fetch()
        self.assertEqual(result.completion, 'success_after_deadline')
        self.assertIsNone(result.output)

    def test_invalid_request_is_rejected_before_storage_call(self):
        self.assertEqual(self.fetch(cid='').outcome, 'invalid_input')
        self.assertEqual(self.cli.calls, [])

    def test_opaque_cid_is_passed_as_a_literal(self):
        self.cli.events = [terminal('opaque_CID-1')]
        self.assertEqual(self.fetch(cid='opaque_CID-1').outcome, 'verified')

    def test_pre_dispatch_receiver_error_is_not_a_retrieval_timeout(self):
        def unavailable(*args, deadline):
            raise CliError('receiver_unavailable')
        self.cli.request = unavailable
        result = self.fetch()
        self.assertEqual((result.outcome, result.phase, result.dispatch),
                         ('receiver_not_ready', 'readiness', 'not_attempted'))

    def test_reference_bytes_must_match_even_with_correct_digest(self):
        reference = self.root/'reference'
        reference.write_bytes(b'xyz')
        request = Request('cid', hashlib.sha256(b'abc').hexdigest(), 3, 2, reference=reference)
        result = retrieve(request, self.receiver, self.cli, self.root, clock=self.cli.clock)
        self.assertEqual(result.outcome, 'integrity_mismatch')
        self.assertIsNone(result.output)

    def test_same_cid_terminal_present_before_dispatch_quarantines_instance(self):
        self.cli.early = [terminal()]
        self.assertEqual(self.fetch().outcome, 'stale_event')
        self.cli.early = []
        self.assertEqual(self.fetch().outcome, 'receiver_reserved')
        self.assertNotIn('downloadToUrl', self.cli.calls)

    def test_explicit_completion_failure_is_not_an_integrity_result(self):
        self.cli.events = [terminal(success=False)]
        result = self.fetch()
        self.assertEqual((result.outcome, result.phase, result.completion),
                         ('completion_failed', 'completion', 'failure'))
        self.assertIsNone(result.output)

    def test_already_timed_out_during_dispatch_does_not_guess_session_for_cancel(self):
        self.cli.dispatch_error = 'caller_deadline'
        result = self.fetch()
        self.assertEqual((result.outcome, result.phase, result.dispatch, result.cancellation),
                         ('deadline_exceeded', 'dispatch', 'unknown', 'not_requested'))
        self.assertNotIn('downloadCancel', self.cli.calls)
