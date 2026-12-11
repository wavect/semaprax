import hashlib
import json
from pathlib import Path
import tempfile
import unittest

from runtime_failure_localization import report, verify_transcript


class OfflineReportTests(unittest.TestCase):
    def test_retains_observations_and_separates_measured_from_unavailable_usage(self):
        result = report()
        self.assertEqual(result["observed_localization_commands"], 3)
        self.assertEqual(
            [
                (
                    attempt["trial"],
                    attempt["whole_attempt"]["acceptance_status"],
                    attempt["whole_attempt"]["model_requests"],
                    attempt["whole_attempt"]["final_authored_tokens_proxy"],
                )
                for attempt in result["attempts"]
            ],
            [("semaprax-02", "not_accepted", 18, 7182), ("semaprax-03", "accepted", 55, 8154)],
        )
        for attempt in result["attempts"]:
            with self.subTest(trial=attempt["trial"]):
                self.assertEqual(attempt["exec_transcript"]["status"], "not_supplied")
                self.assertIsNone(attempt["exec_transcript"]["outer_cli_turns"])
                self.assertIsNone(attempt["failing_source_sha256"])
                self.assertIsNone(attempt["failing_input_sha256"])
                self.assertIsNotNone(attempt["whole_attempt"]["conditional_api_equivalent_usd"])
                self.assertIsNone(attempt["whole_attempt"]["actual_billed_usd"])
        self.assertIsNone(result["attributable_model_requests"])
        self.assertIsNone(result["attributable_outer_cli_turns"])
        self.assertIsNone(result["current_compiler_replay"])
        self.assertIsNone(result["fresh_matched_observations"])


class TranscriptVerificationTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.transcript = Path(directory.name) / "trial.jsonl"

    def test_exact_line_hashes_with_lf_crlf_and_unterminated_final_events(self):
        first_event = b'{"type":"item.completed","item":{"aggregated_output":"private payload"}}'
        final_event = b'{"type":"turn.completed"}'
        for separator in (b"\n", b"\r\n"):
            for terminator in (b"", separator):
                with self.subTest(separator=separator, terminator=terminator):
                    raw = first_event + separator + final_event + terminator
                    self.transcript.write_bytes(raw)
                    result = verify_transcript(self.transcript, hashlib.sha256(raw).hexdigest(), (1, 2))
                    self.assertEqual(result, {
                        "status": "verified",
                        "outer_cli_turns": 1,
                        "cited_event_sha256": {
                            "1": hashlib.sha256(first_event + separator[:-1]).hexdigest(),
                            "2": hashlib.sha256(final_event + terminator[:-1]).hexdigest(),
                        },
                    })

    def test_tampering_is_refused_before_a_decode_error(self):
        original = b'{"type":"turn.completed"}\n'
        self.transcript.write_bytes(original + b'{')
        with self.assertRaisesRegex(ValueError, "digest differs"):
            verify_transcript(self.transcript, hashlib.sha256(original).hexdigest(), (1,))

    def test_missing_cited_event_is_refused_with_a_matching_digest(self):
        raw = b'{"type":"turn.completed"}\n'
        self.transcript.write_bytes(raw)
        with self.assertRaisesRegex(ValueError, "missing one or more cited events"):
            verify_transcript(self.transcript, hashlib.sha256(raw).hexdigest(), (2,))

    def test_all_decoded_events_require_an_object_and_string_type(self):
        good_line = b'{"type":"turn.completed"}\n'
        for bad_line in (b'[]', b'{}', b'{"type":7}'):
            with self.subTest(bad_line=bad_line):
                raw = good_line + bad_line
                self.transcript.write_bytes(raw)
                with self.assertRaisesRegex(ValueError, "invalid exec event"):
                    verify_transcript(self.transcript, hashlib.sha256(raw).hexdigest(), (1,))
        raw = good_line + b'{'
        self.transcript.write_bytes(raw)
        with self.assertRaises(json.JSONDecodeError):
            verify_transcript(self.transcript, hashlib.sha256(raw).hexdigest(), (1,))
