import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

import check


def wire(value):
    return json.dumps(value, separators=(",", ":")).encode() + b"\n"


def diagnostic(severity="error"):
    return {
        "code": "SPX-T203",
        "severity": severity,
        "message": "bad",
        "path": "probe.spx",
        "location": {"line": 1, "column": 1, "start": 0, "end": 1},
        "help": None,
    }


FOOTER = {"status": "verified", "path": "probe.spx", "revision": "sha256:abc"}


class Protocol(unittest.TestCase):
    def test_check_outcomes_and_warnings(self):
        accepted = check.check_output(
            0, wire(diagnostic("warning")) + wire(FOOTER), b""
        )
        self.assertEqual(
            (accepted["status"], accepted["warnings"], accepted["errors"]),
            ("accepted", 1, 0),
        )
        rejected = check.check_output(1, wire(diagnostic()), b"")
        self.assertEqual((rejected["status"], rejected["errors"]), ("rejected", 1))

    def test_check_refuses_contradictions_duplicates_and_partial_output(self):
        for code, output, error in [
            (0, wire(diagnostic()), b""),
            (1, wire(FOOTER), b""),
            (0, wire(FOOTER) + wire(diagnostic("warning")), b""),
            (0, wire(FOOTER) + wire(FOOTER), b""),
            (0, b'{"status":"verified","status":"verified"}\n', b""),
            (0, wire(FOOTER)[:-1], b""),
            (0, wire(FOOTER), b"warning"),
            (2, wire(diagnostic()), b""),
        ]:
            with (
                self.subTest(output=output),
                self.assertRaises((ValueError, UnicodeError)),
            ):
                check.check_output(code, output, error)

    def test_requires_only_is_an_obligation(self):
        graph = wire(
            {"revision": "rev", "nodes": [{"kind": "function", "id": "demo.f"}]}
        )
        snapshot = {
            "complete": True,
            "total": 1,
            "unsupported_kinds": {},
            "functions": {"demo.f": {"requires": 1, "ensures": 0}},
        }
        with mock.patch.object(check.policy, "snapshot_module", return_value=snapshot):
            result, _ = check.inventory(graph, b"", "sha256:x", "rev")
        self.assertEqual(
            (
                result["contracted"],
                result["requires_contracts"],
                result["ensures_contracts"],
            ),
            (1, 1, 0),
        )

    def test_function_details_preserve_unknowns_and_clause_counts(self):
        graph = wire(
            {
                "revision": "rev",
                "nodes": [
                    {"kind": "function", "id": "demo.a"},
                    {"kind": "function", "id": "demo.b"},
                    {"kind": "function_template", "id": "demo.t"},
                ],
            }
        )
        snapshot = {
            "complete": False,
            "total": 2,
            "unsupported_kinds": {"function_template": 1},
            "functions": {
                "demo.a": {"requires": 1, "ensures": 0},
                "demo.b": {"requires": 0, "ensures": 0},
            },
        }
        with mock.patch.object(check.policy, "snapshot_module", return_value=snapshot):
            inv, _ = check.inventory(graph, b"", "sha256:x", "rev", True)
        detail = inv["functions"]
        self.assertEqual(detail["status"], "incomplete")
        self.assertEqual(detail["counts"], {"inventoried": 2, "unknown": 1})
        self.assertEqual(
            (detail["rows"][0]["requires"], detail["rows"][0]["ensures"]), (1, 0)
        )
        self.assertEqual(detail["rows"][2]["reason"], "unsupported_callable_kind")
        with mock.patch.object(
            check.policy, "snapshot_module", side_effect=ValueError("unsupported")
        ):
            inv, _ = check.inventory(graph, b"", "sha256:x", "rev", True)
        self.assertEqual(inv["functions"]["counts"], {"unknown": 3})
        self.assertIsNone(inv["functions"]["rows"][0]["requires"])

    def test_trace_authenticates_clause_and_exact_outcome(self):
        nodes = {
            "test.f": {"requires_graph": [{"id": "r"}], "ensures_graph": [{"id": "e"}]}
        }
        expected = {"kind": "returned", "type": "i64", "value": "4"}
        doc = {
            "schema": "semaprax.contract-trace.v1",
            "revision": "rev",
            "source": "src",
            "function": "test.f",
            "outcome": {"kind": "returned", "value": 4},
            "dropped": 0,
            "events": [
                {
                    "function": "test.f",
                    "phase": "requires",
                    "clause": "r",
                    "outcome": "passed",
                }
            ],
        }
        self.assertEqual(
            check.coverage.trace(doc, "src", "rev", "test.f", nodes, expected, 0), doc
        )
        for change in (
            {"source": "other"},
            {"dropped": True},
            {"outcome": {"kind": "returned", "value": 5}},
            {
                "events": [
                    {
                        "function": "test.f",
                        "phase": "requires",
                        "clause": "e",
                        "outcome": "passed",
                    }
                ]
            },
        ):
            with self.assertRaises((ValueError, KeyError, TypeError)):
                check.coverage.trace(
                    {**doc, **change}, "src", "rev", "test.f", nodes, expected, 0
                )

    def test_brief_preserves_unknown_function_count_when_omitted(self):
        detail = {
            "status": "incomplete",
            "counts": {"inventoried": 1, "unknown": 1},
            "total": 2,
            "rows": [{"id": "ok"}, {"id": "unknown"}],
        }
        report = {
            "decision": "incomplete_or_failed",
            "check": {"status": "accepted", "errors": 0, "warnings": 0},
            "inventory": {"status": "incomplete", "functions": detail},
            "contract_evidence": "incomplete",
            "cases": {"status": "not_requested", "rows": []},
        }
        full = json.loads(check.brief(report, 4096))
        full["functions"].update(rows=[], omitted=2)
        summary = json.loads(check.brief(report, len(check.review.encode(full))))
        self.assertEqual(
            summary["functions"]["counts"], {"inventoried": 1, "unknown": 1}
        )
        self.assertEqual(summary["functions"]["omitted"], 2)

    def test_rejection_retains_requested_ids(self):
        scratch = os.environ.get("SEMAPRAX_AUDIT_SCRATCH")
        if not scratch:
            self.skipTest("set SEMAPRAX_AUDIT_SCRATCH to SSD scratch")
        with tempfile.TemporaryDirectory(dir=scratch) as root:
            source = Path(root) / "bad.spx"
            source.write_bytes(b"x")
            roots = Path(root) / "roots.json"
            roots.write_bytes(b'["test.b","test.a"]\n')
            with mock.patch.object(
                check, "run_command", return_value=(1, wire(diagnostic()), b"")
            ):
                report, status = check.audit(
                    Path(sys.executable), source, roots, Path(scratch), True
                )
            self.assertEqual(status, 3)
            self.assertEqual(
                report["cases"]["rows"],
                [
                    {"id": "test.a", "outcome": "not_run"},
                    {"id": "test.b", "outcome": "not_run"},
                ],
            )
            self.assertEqual(report["contract_evidence"], "not_run")

    def test_analysis_tool_drift_refuses_report(self):
        scratch = os.environ.get("SEMAPRAX_AUDIT_SCRATCH")
        if not scratch:
            self.skipTest("set SEMAPRAX_AUDIT_SCRATCH to SSD scratch")
        with tempfile.TemporaryDirectory(dir=scratch) as root:
            source = Path(root) / "bad.spx"
            source.write_bytes(b"x")
            original = check.regression.file_digest
            seen = 0

            def changed(path):
                nonlocal seen
                if Path(path) == Path(check.__file__).resolve():
                    seen += 1
                    if seen > 1:
                        return "sha256:changed"
                return original(path)

            with (
                mock.patch.object(
                    check, "run_command", return_value=(1, wire(diagnostic()), b"")
                ),
                mock.patch.object(check.regression, "file_digest", side_effect=changed),
            ):
                with self.assertRaisesRegex(ValueError, "drift"):
                    check.audit(
                        Path(sys.executable), source, None, Path(scratch), False
                    )

    def test_inventory_must_match_revision(self):
        with self.assertRaises(ValueError):
            check.inventory(
                wire({"revision": "other", "nodes": []}), b"", "sha256:x", "sha256:y"
            )

    def test_all_requested_cases_and_strict_zero_case_are_not_success(self):
        accepted, complete = {"status": "accepted"}, {"status": "complete"}
        self.assertEqual(
            check.overall(accepted, complete, [], True), "incomplete_or_failed"
        )
        self.assertEqual(
            check.overall(accepted, complete, [], False, True), "incomplete_or_failed"
        )
        for outcome in (
            "unsupported",
            "fuel_exhausted",
            "runtime_failed",
            "postcondition_failed",
        ):
            self.assertEqual(
                check.overall(
                    accepted,
                    complete,
                    [{"outcome": "returned"}, {"outcome": outcome}],
                    False,
                    True,
                ),
                "incomplete_or_failed",
            )
        self.assertEqual(
            check.overall(
                accepted,
                {"status": "incomplete"},
                [{"outcome": "returned"}],
                True,
                True,
            ),
            "incomplete_or_failed",
        )

    def test_brief_keeps_counts_and_decision_when_all_rows_omitted(self):
        rows = [
            {"id": "test.a", "outcome": "returned"},
            {"id": "test.b", "outcome": "postcondition_failed"},
        ]
        report = {
            "decision": "incomplete_or_failed",
            "check": {"status": "accepted", "errors": 0, "warnings": 1},
            "inventory": {"status": "complete"},
            "contract_evidence": "not_requested",
            "cases": {"status": "incomplete_or_failed", "rows": rows},
        }
        full = json.loads(check.brief(report, 4096))
        budget = len(check.review.encode({**full, "rows": [], "omitted": 2}))
        summary = json.loads(check.brief(report, budget))
        self.assertEqual(
            summary["case_counts"], {"postcondition_failed": 1, "returned": 1}
        )
        self.assertEqual(summary["decision"], "incomplete_or_failed")
        self.assertEqual((summary["rows"], summary["omitted"]), ([], 2))
        with self.assertRaises(ValueError):
            check.brief(report, 1)

    def test_compiler_output_limit(self):
        scratch = os.environ.get("SEMAPRAX_AUDIT_SCRATCH")
        if not scratch:
            self.skipTest("set SEMAPRAX_AUDIT_SCRATCH to SSD scratch")
        with tempfile.TemporaryDirectory(dir=scratch) as root:
            with self.assertRaises(ValueError):
                check.run_command(
                    [
                        sys.executable,
                        "-c",
                        'import sys; sys.stdout.write("x" * 100000)',
                    ],
                    root,
                    1024,
                )


@unittest.skipUnless(
    os.environ.get("SPX") and os.environ.get("SEMAPRAX_AUDIT_SCRATCH"),
    "set SPX and SEMAPRAX_AUDIT_SCRATCH",
)
class Live(unittest.TestCase):
    def test_valid_failed_and_stale_replay(self):
        repo = Path(__file__).resolve().parents[2]
        fixture = repo / "benchmarks/cross-language-v1/kodo/mutation_comparison"
        compiler = Path(os.environ["SPX"])
        scratch = Path(os.environ["SEMAPRAX_AUDIT_SCRATCH"])
        baseline, roots = fixture / "weak-baseline.spx", fixture / "weak-roots.json"
        report, status = check.audit(compiler, baseline, roots, scratch, True)
        self.assertEqual(status, 0)
        self.assertEqual(report["check"]["status"], "accepted")
        self.assertEqual(report["cases"]["rows"][0]["outcome"], "returned")
        failing, failing_status = check.audit(
            compiler, fixture / "weak-detected.spx", roots, scratch, True
        )
        self.assertEqual(failing_status, 3)
        self.assertEqual(failing["cases"]["rows"][0]["outcome"], "postcondition_failed")
        with tempfile.TemporaryDirectory(dir=scratch) as tmp:
            receipt = Path(tmp) / "receipt.json"
            receipt.write_bytes(check.review.encode(report))
            cmd = [
                sys.executable,
                "-I",
                "-B",
                str(Path(check.__file__)),
                "--compiler",
                str(compiler),
                "--source",
                str(baseline),
                "--roots",
                str(roots),
                "--scratch",
                str(scratch),
                "--strict",
                "--verify",
                str(receipt),
            ]
            verified = subprocess.run(cmd, capture_output=True, timeout=300)
            self.assertEqual(verified.returncode, 0, verified.stderr)
            receipt.write_bytes(b"{}\n")
            stale = subprocess.run(cmd, capture_output=True, timeout=300)
            self.assertEqual(stale.returncode, 1)
            self.assertEqual(stale.stdout, b"")
            bad = Path(tmp) / "bad.spx"
            bad.write_text("module demo;\nfn broken(\n")
            result, exit_code = check.audit(compiler, bad, roots, scratch, True)
            self.assertEqual(exit_code, 3)
            self.assertEqual(result["check"]["status"], "rejected")
            self.assertEqual(result["cases"]["rows"][0]["outcome"], "not_run")
