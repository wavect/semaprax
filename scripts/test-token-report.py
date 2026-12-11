#!/usr/bin/env python3
"""Offline unit and subprocess checks for ``scripts/token_report.py``."""

import hashlib
import importlib.util
import json
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock


ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "scripts"))
spec = importlib.util.spec_from_file_location("token_report", ROOT / "scripts" / "token_report.py")
report = importlib.util.module_from_spec(spec)
spec.loader.exec_module(report)


class TokenizerFingerprintTests(unittest.TestCase):
    def test_exact_vocabulary_json_with_empty_and_multiple_batches(self):
        from token_measurement import tokenizer_fingerprint

        pattern = '🦀\n"'
        specials = {'<雪>': 7, '"': 12}
        for size in (0, 1, 1024, 1025, 2049):
            with self.subTest(size=size):
                ranks = {i.to_bytes(2, "little"): i for i in reversed(range(size))}
                encoding = SimpleNamespace(_pat_str=pattern, _mergeable_ranks=ranks,
                                           _special_tokens=specials)
                rows = [[key.hex(), rank] for key, rank in sorted(ranks.items())]
                canonical = json.dumps([pattern, rows, sorted(specials.items())],
                                       separators=(",", ":"), ensure_ascii=True).encode("ascii")
                self.assertEqual(tokenizer_fingerprint(encoding),
                                 "sha256:" + hashlib.sha256(canonical).hexdigest())


class ArithmeticTests(unittest.TestCase):
    def counts(self, baseline, actual):
        with mock.patch.object(report, "measure_utf8", side_effect=[(baseline, {"name": "cl100k_base"}), (actual, {"name": "cl100k_base"})]):
            return report.comparison_counts(b"baseline", b"actual", "cl100k_base", False)[0]

    def test_signed_arithmetic_and_exact_fraction(self):
        self.assertEqual(self.counts(1000, 800), {
            "measurement_status": "measured", "baseline_tokens": 1000, "actual_tokens": 800,
            "delta_tokens": 200, "delta_fraction": {"numerator": 200, "denominator": 1000},
            "delta_percentage": 20.0,
        })
        growth = self.counts(1000, 1100)
        self.assertEqual(growth["delta_tokens"], -100)
        self.assertEqual(growth["delta_fraction"], {"numerator": -100, "denominator": 1000})
        self.assertEqual(growth["delta_percentage"], -10.0)
        zero = self.counts(0, 0)
        self.assertEqual(zero["delta_tokens"], 0)
        self.assertIsNone(zero["delta_fraction"])
        self.assertIsNone(zero["delta_percentage"])

    def test_bytes_only_never_claims_a_token_saving(self):
        with mock.patch.object(report, "measure_utf8", side_effect=report.TokenizerUnavailable("missing")):
            result, metadata = report.comparison_counts(b"a", b"b", "cl100k_base", True)
        self.assertIsNone(metadata)
        self.assertEqual(result["measurement_status"], "tokenizer_unavailable")
        self.assertTrue(all(result[key] is None for key in ("baseline_tokens", "actual_tokens", "delta_tokens", "delta_fraction", "delta_percentage")))


class CompilerCaptureTests(unittest.TestCase):
    def test_exact_stdout_limit_accepts_binary_data_and_one_more_byte_refuses(self):
        def command(count):
            return [sys.executable, "-c", f"import sys; sys.stdout.buffer.write(bytes([255]) * {count})"]

        with mock.patch.object(report, "MAX_TEXT_BYTES", 128):
            self.assertEqual(report.run_bounded(command(128), ROOT, 10), bytes([255]) * 128)
            with self.assertRaisesRegex(report.ReportError, "compiler output exceeds 128 bytes"):
                report.run_bounded(command(129), ROOT, 10)

    def test_tools_keep_their_distinct_diagnostic_boundaries(self):
        import benchmark_compact_projection as benchmark

        command = [sys.executable, "-c", (
            "import sys; sys.stdout.write('discard'); "
            "sys.stderr.buffer.write(bytes.fromhex('f09f9a80') * 5000); sys.exit(7)"
        )]
        with self.assertRaises(report.ReportError) as failure:
            report.run_bounded(command, ROOT, 10)
        self.assertEqual(str(failure.exception), "compiler failed (7): " + "🚀" * 1024)
        with self.assertRaises(RuntimeError) as failure:
            benchmark.run_bounded(command, ROOT, 10)
        self.assertEqual(str(failure.exception), "CLI failed (7): " + "🚀" * 4096)


class BoundaryTests(unittest.TestCase):
    def test_framed_metadata_retains_unicode_and_whitespace_boundary(self):
        payload = "SEMAPRAX-MODEL-TEXT 2\nprofile 5 graph\nroot 5 é id\nsource_revision 3 rev\n".encode("utf-8")
        self.assertEqual(report.framed_metadata(payload), {"profile": "graph", "root": "é id", "source_revision": "rev"})

    def test_executable_hash_accepts_non_utf8_bytes(self):
        with tempfile.TemporaryDirectory() as directory:
            executable = Path(directory) / "compiler"
            executable.write_bytes(b"\xff\x00compiler")
            self.assertEqual(report.executable_sha256(executable), report.sha256(b"\xff\x00compiler"))

    def test_projection_report_uses_replay_and_does_not_copy_input_text_or_path(self):
        with tempfile.TemporaryDirectory() as directory:
            directory = Path(directory)
            source = directory / "secret.spx"
            source.write_text("TOP_SECRET_123\n", encoding="utf-8")
            # Python executes each mock subcommand from the fixture directory.
            # Pass the interpreter as an argv element so spaces in its path survive.
            (directory / "version").write_text(
                "import json, sys\n"
                "assert sys.argv[1:] == ['--json']\n"
                "print(json.dumps({'schema':'semaprax.version.v1','version':'0.test','commit':None}))\n",
                encoding="utf-8",
            )
            (directory / "compact").write_text(
                "import sys\n"
                "if '--replay' in sys.argv:\n"
                " sys.stdout.buffer.write(b'{\\\"selected\\\":true}')\n"
                "else:\n"
                " sys.stdout.buffer.write(b'SEMAPRAX-COMPACT 1\\nprofile 5 graph\\nroot 1 *\\nsource_revision 3 rev\\nsource_digest 1 x\\ndict 0\\nbody\\n{}')\n",
                encoding="utf-8",
            )
            args = report.parser().parse_args([
                "projection", "--semaprax", sys.executable, "--input", str(source), "--profile", "graph",
                "--encoding", "model-text", "--measurement-tokenizer", "cl100k_base", "--output", str(directory / "out.json"),
            ])
            counts = [(5, {"name": "cl100k_base"}), (4, {"name": "cl100k_base"})]
            with mock.patch.object(Path, "cwd", return_value=directory), mock.patch.object(
                report, "measure_utf8", side_effect=counts
            ):
                document = report.projection(args)
            rendered = json.dumps(document)
            self.assertEqual(document["baseline_kind"], "same_selected_json")
            self.assertEqual(document["counts"]["delta_tokens"], 1)
            self.assertNotIn("TOP_SECRET_123", rendered)
            self.assertNotIn(str(source), rendered)
            self.assertIn("root_sha256", document)

    def test_closed_producer_options_reject_unrelated_flags(self):
        with self.assertRaisesRegex(report.ReportError, "not admitted"):
            report.validate_producer_options("context", [["--replay", "surprise"]])

    def test_session_aggregates_only_metadata_by_tokenizer_boundary_and_reference(self):
        with tempfile.TemporaryDirectory() as directory:
            events = Path(directory) / "events.jsonl"
            events.write_text(
                '{"schema":"semaprax.token-observation.v1","eventId":"one","sessionId":"secret","attemptSequence":1,"deliverySequence":1,"method":"compact","boundary":"envelope","subjectRevision":"rev","outcome":"success","status":"measured","bytes":10,"digest":"sha256:a","tokenizer":"cl100k_base","tokenizerFingerprint":"sha256:t","tokens":8,"referenceKind":"same_selected_json","baselineTokens":10}\n'
                '{"schema":"semaprax.token-observation.v1","eventId":"two","sessionId":"secret","attemptSequence":2,"deliverySequence":2,"method":"compact","boundary":"envelope","subjectRevision":"rev","outcome":"success","status":"measured","bytes":12,"digest":"sha256:b","tokenizer":"cl100k_base","tokenizerFingerprint":"sha256:t","tokens":9,"referenceKind":"same_selected_json","baselineTokens":10}\n',
                encoding="utf-8",
            )
            args = report.parser().parse_args(["session", "--events", str(events), "--output", str(Path(directory) / "out.json")])
            document = report.session(args)
        self.assertEqual(document["events"], 2)
        self.assertNotIn("secret", json.dumps(document))
        self.assertEqual(document["groups"][0]["coverage"], {"events": 2, "token_measured": 2, "baseline_available": 2, "paired": 2})
        self.assertEqual(document["groups"][0]["tokens"], 17)
        self.assertEqual(document["schema"], report.SESSION_SCHEMA)
        self.assertEqual(document["groups"][0]["methods"], [{"method": "compact", "events": 2, "paired": 2, "paired_actual_tokens": 17, "paired_baseline_tokens": 20}])
        self.assertEqual(document["groups"][0]["largest_reductions"], [{"method": "compact", "delta_tokens": 2}, {"method": "compact", "delta_tokens": 1}])

    def test_session_tracks_regressions_per_method_without_retaining_event_identity(self):
        with tempfile.TemporaryDirectory() as directory:
            events = Path(directory) / "events.jsonl"
            common = {"schema": "semaprax.token-observation.v1", "sessionId": "private", "attemptSequence": 1, "deliverySequence": 1, "boundary": "response", "subjectRevision": "rev", "outcome": "success", "status": "measured", "bytes": 10, "digest": "sha256:a", "tokenizer": "cl100k_base", "tokenizerFingerprint": "sha256:t", "referenceKind": "paired"}
            rows = [
                {**common, "eventId": "private-a", "method": "toolA", "tokens": 120, "baselineTokens": 100},
                {**common, "eventId": "private-b", "method": "toolB", "tokens": 80, "baselineTokens": 100},
            ]
            events.write_text("\n".join(json.dumps(row) for row in rows) + "\n", encoding="utf-8")
            document = report.session(report.parser().parse_args(["session", "--events", str(events), "--output", str(Path(directory) / "out.json")]))
        group = document["groups"][0]
        self.assertEqual([(row["method"], row["paired_actual_tokens"]) for row in group["methods"]], [("toolA", 120), ("toolB", 80)])
        self.assertEqual(group["largest_reductions"], [{"method": "toolB", "delta_tokens": 20}])
        self.assertEqual(group["largest_regressions"], [{"method": "toolA", "delta_tokens": -20}])
        self.assertNotIn("private", json.dumps(document))

    def test_session_uses_only_successful_paired_events_for_reduction_and_deduplicates_delivery(self):
        with tempfile.TemporaryDirectory() as directory:
            events = Path(directory) / "events.jsonl"
            common = {"schema": "semaprax.token-observation.v1", "sessionId": "session", "attemptSequence": 1, "deliverySequence": 1, "method": "tool", "boundary": "response", "subjectRevision": None, "status": "measured", "bytes": 1, "tokenizer": "t", "tokenizerFingerprint": "sha256:t", "referenceKind": "paired"}
            rows = [
                {**common, "eventId": "one", "outcome": "success", "digest": "sha256:a", "tokens": 800, "baselineTokens": 1000},
                {**common, "eventId": "two", "outcome": "success", "digest": "sha256:b", "tokens": 120, "baselineTokens": 100},
                {**common, "eventId": "three", "outcome": "error", "digest": "sha256:c", "tokens": 1, "baselineTokens": 999},
            ]
            events.write_text("\n".join(json.dumps(row) for row in rows + [rows[0]]) + "\n", encoding="utf-8")
            document = report.session(report.parser().parse_args(["session", "--events", str(events), "--output", str(Path(directory) / "out.json")]))
        group = document["groups"][0]
        self.assertEqual(document["events"], 3)
        self.assertEqual(group["coverage"]["paired"], 2)
        self.assertEqual((group["paired_baseline_tokens"], group["paired_actual_tokens"]), (1100, 920))
        self.assertEqual(group["tokens"], 921, "all observed totals remain separate from paired totals")


class ShowTests(unittest.TestCase):
    def projection(self):
        return {
            "schema": report.SCHEMA, "report_kind": "projection", "baseline_kind": "same_selected_json",
            "source_revision": "rev-1", "actual_kind": "compact_model-text",
            "baseline": {"utf8_bytes": 1000}, "actual": {"utf8_bytes": 1200},
            "tokenizer": {"name": "cl100k_base", "vocabulary_fingerprint": "sha256:" + "a" * 64},
            "counts": {"measurement_status": "measured", "baseline_tokens": 100, "actual_tokens": 120, "delta_tokens": -20, "delta_percentage": -20.0},
        }

    def test_show_renders_negative_counts_and_markdown_as_literal_text(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "token-report.json"
            path.write_text(json.dumps(self.projection()), encoding="utf-8")
            args = report.parser().parse_args(["show", str(path), "--format", "markdown"])
            shown = report.show(args)
        self.assertIn("+20 tokens used versus reference.", shown)
        self.assertIn("Current revision not verified.", shown)
        self.assertIn("Tokenizer fingerprint: sha256:" + "a" * 64, shown)
        self.assertTrue(shown.startswith("# SEMAPRAX token report snapshot\n\n```text\n"))

    def test_legacy_v1_session_shape_without_paired_fields_remains_readable(self):
        value = {
            "schema": "semaprax.token-comparison-session.v1", "report_kind": "session",
            "events": 1, "malformed_events": 0, "comparison_identity": "sha256:" + "a" * 64,
            "event_stream_sha256": "sha256:" + "b" * 64,
            "groups": [{
                "tokenizer": "cl100k_base", "tokenizer_fingerprint": "sha256:" + "c" * 64,
                "boundary": "mcp_content_0_text", "reference_kind": None,
                "coverage": {"events": 1, "token_measured": 1, "baseline_available": 0},
                "outcomes": {"success": 1}, "statuses": {"measured": 1},
                "bytes": 658, "tokens": 267, "baseline_tokens": 0,
            }],
        }
        shown = report.show_text(value)
        self.assertIn("Measured pairs: unavailable in this v1 snapshot (1 responses)", shown)
        self.assertIn("Tokenizer fingerprint: sha256:" + "c" * 64, shown)
        self.assertIn("Paired token reduction unavailable; this v1 snapshot has no paired totals.", shown)
        self.assertNotIn("No token difference versus reference", shown)

    def test_show_rejects_duplicate_keys_and_refuses_an_unrequested_overwrite(self):
        with tempfile.TemporaryDirectory() as directory:
            directory = Path(directory)
            path = directory / "token-report.json"
            path.write_text('{"schema":"x","schema":"y"}', encoding="utf-8")
            with self.assertRaisesRegex(report.ReportError, "duplicate JSON key"):
                report.show(report.parser().parse_args(["show", str(path)]))
            path.write_text(json.dumps(self.projection()), encoding="utf-8")
            output = directory / "summary.md"
            output.write_text("keep", encoding="utf-8")
            with self.assertRaisesRegex(report.ReportError, "refusing to overwrite"):
                report.main_with_args if False else report.write_rendered(output, "new", False)


if __name__ == "__main__":
    unittest.main()
