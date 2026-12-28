import hashlib
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import runtime_failure_localization as localization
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


class PairedTraceTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.recount = json.loads(localization.RECOUNT.read_bytes())
        self.files = {}
        for trial in self.recount["trials"]:
            number = trial["number"]
            if trial["arm"] != "semaprax" or number not in (2, 3):
                continue
            thread = f"private-thread-{number}"
            traces = {
                "exec": (json.dumps({"type": "thread.started", "thread_id": thread}) + "\n").encode()
                        + b'{"type":"item.completed","output":"private output"}\n' * 49
                        + b'{"type":"turn.completed"}\n',
                "rollout": (json.dumps({"type": "session_meta", "payload": {"id": thread}}) + "\n").encode()
                           + b'{"type":"event_msg","payload":{"text":"private prompt"}}\n',
            }
            for kind, raw in traces.items():
                suffix = "jsonl" if kind == "exec" else "rollout.jsonl"
                path = self.root / f"semaprax-{number:02d}.{suffix}"
                path.write_bytes(raw)
                self.files[number, kind] = path
                trial["evidence_sha256"][kind] = localization.sha256(raw)
        self.receipt = self.root / "recount.json"
        self.receipt.write_bytes(json.dumps(self.recount).encode())
        pins = patch.multiple(localization, RECOUNT=self.receipt,
                              RECOUNT_SHA256=localization.sha256(self.receipt.read_bytes()))
        pins.start()
        self.addCleanup(pins.stop)

    def test_pair_adds_only_digest_evidence_to_the_exec_report(self):
        paired = report(self.root, verify_rollouts=True)
        self.assertNotIn("private", json.dumps(paired))
        for attempt in paired["attempts"]:
            pair = attempt.pop("trace_pair")
            self.assertEqual(pair["status"], "verified")
            self.assertEqual(pair["observed_sha256"], pair["expected_sha256"])
            self.assertEqual(attempt["rollout_sha256"], pair["observed_sha256"]["rollout"])
            self.assertIsNone(attempt["failing_input_sha256"])
            self.assertIsNone(attempt["failing_source_sha256"])
        self.assertFalse(any("trace_pair" in row for row in report()["attempts"]))
        self.files[3, "rollout"].unlink()
        self.assertEqual(paired, report(self.root))
        with self.assertRaises(ValueError):
            report(verify_rollouts=True)

    def test_missing_swapped_or_changed_second_pair_never_returns_partial_evidence(self):
        for kind in ("exec", "rollout"):
            path = self.files[3, kind]
            raw = path.read_bytes()
            for bad in (None, self.files[2, kind].read_bytes(), raw.replace(b"private ", b"changed ")):
                with self.subTest(kind=kind, missing=bad is None):
                    if bad is None:
                        path.unlink()
                    else:
                        path.write_bytes(bad)
                    with self.assertRaises(ValueError) as caught:
                        report(self.root, verify_rollouts=True)
                    self.assertNotIn("private", str(caught.exception))
            path.write_bytes(raw)
        self.receipt.write_bytes(self.receipt.read_bytes() + b" ")
        with self.assertRaisesRegex(ValueError, "recount digest"):
            report(self.root, verify_rollouts=True)

    def test_matching_hash_alone_cannot_validate_malformed_or_foreign_rollout(self):
        path = self.files[3, "rollout"]
        raw = path.read_bytes()
        for changed in (b"", raw + b'{"private":', raw + b"\xff\n", raw + b"[]\n",
                        raw + b'{"type":"a","type":"b"}\n', raw + raw,
                        raw.replace(b"private-thread-3", b"private-thread-2")):
            path.write_bytes(changed)
            for trial in self.recount["trials"]:
                if trial["arm"] == "semaprax" and trial["number"] == 3:
                    trial["evidence_sha256"]["rollout"] = localization.sha256(changed)
            self.receipt.write_bytes(json.dumps(self.recount).encode())
            with patch.object(localization, "RECOUNT_SHA256", localization.sha256(self.receipt.read_bytes())):
                with self.assertRaises(ValueError) as caught:
                    report(self.root, verify_rollouts=True)
                self.assertNotIn("private", str(caught.exception))

    def test_exact_record_and_trace_limits_and_one_over(self):
        files = [path.read_bytes() for path in self.files.values()]
        total = max(map(len, files))
        event = max(len(line) for raw in files for line in raw.splitlines(keepends=True))
        with patch.multiple(localization, MAX_TRACE_BYTES=total, MAX_EVENT_BYTES=event):
            report(self.root, verify_rollouts=True)
        for field, cap in [("MAX_TRACE_BYTES", total), ("MAX_EVENT_BYTES", event)]:
            with patch.object(localization, field, cap - 1), self.assertRaisesRegex(ValueError, "limits"):
                report(self.root, verify_rollouts=True)
