"""Calendar-specific strict audit, brief/replay, and contract evidence controls."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import check

ROOT = Path(__file__).resolve().parents[2]
CALENDAR = ROOT / "benchmarks/cross-language-v1/ailang/calendar/calendar.spx"


class CalendarOffline(unittest.TestCase):
    def test_strict_needs_a_case_and_conclusive_results(self):
        accepted, complete = {"status": "accepted"}, {"status": "complete"}
        self.assertEqual(
            check.overall(accepted, complete, [], True, True), "incomplete_or_failed"
        )
        for outcome in (
            "unsupported",
            "postcondition_failed",
            "runtime_failed",
            "fuel_exhausted",
        ):
            self.assertEqual(
                check.overall(accepted, complete, [{"outcome": outcome}], True, True),
                "incomplete_or_failed",
            )
        self.assertEqual(
            check.overall(accepted, complete, [{"outcome": "returned"}], True, True),
            "observed",
        )

    def test_brief_omission_never_changes_case_counts(self):
        rows = [
            {"id": "app.main", "outcome": "unsupported"},
            {"id": "date.days", "outcome": "unsupported"},
        ]
        report = {
            "decision": "incomplete_or_failed",
            "check": {"status": "accepted", "errors": 0, "warnings": 0},
            "inventory": {"status": "complete"},
            "contract_evidence": "not_requested",
            "cases": {"status": "incomplete_or_failed", "rows": rows},
        }
        full = json.loads(check.brief(report, 4096))
        empty = dict(full, rows=[], omitted=2)
        budget = len(check.review.encode(empty))
        brief = json.loads(check.brief(report, budget))
        self.assertEqual(brief["case_counts"], {"unsupported": 2})
        self.assertEqual(brief["omitted"], 2)
        self.assertEqual(brief["rows"], [])
        self.assertEqual(brief["decision"], "incomplete_or_failed")
        with self.assertRaises(ValueError):
            check.brief(report, budget - 1)


@unittest.skipUnless(
    os.environ.get("SPX") and os.environ.get("SEMAPRAX_AUDIT_SCRATCH"),
    "set SPX and SEMAPRAX_AUDIT_SCRATCH",
)
class CalendarLive(unittest.TestCase):
    def setUp(self):
        self.compiler = Path(os.environ["SPX"])
        self.scratch = Path(os.environ["SEMAPRAX_AUDIT_SCRATCH"])
        self.assertTrue(self.compiler.is_absolute() and self.scratch.is_absolute())
        self.temp = tempfile.TemporaryDirectory(
            prefix="calendar-audit-tests-", dir=self.scratch
        )
        self.addCleanup(self.temp.cleanup)
        self.work = Path(self.temp.name)

    def cli(self, source, roots, *extra):
        cmd = [
            sys.executable,
            "-I",
            "-B",
            str(Path(check.__file__).resolve()),
            "--compiler",
            str(self.compiler),
            "--source",
            str(source),
            "--scratch",
            str(self.scratch),
        ]
        if roots is not None:
            cmd += ["--roots", str(roots)]
        return subprocess.run(cmd + list(extra), capture_output=True, timeout=300)

    def test_calendar_unsupported_roots_brief_replay_and_input_drift(self):
        source = self.work / "calendar.spx"
        original = CALENDAR.read_bytes()
        source.write_bytes(original)
        roots = self.work / "roots.json"
        roots.write_text('["app.main", "date.days", "date.leap"]\n')
        report, status = check.audit(self.compiler, source, roots, self.scratch, True)
        self.assertEqual(status, 3)
        self.assertEqual(report["check"]["status"], "accepted")
        self.assertEqual(report["inventory"]["status"], "complete")
        self.assertGreaterEqual(report["inventory"]["contracted"], 2)
        self.assertEqual(report["contract_evidence"], "not_requested")
        self.assertEqual(
            [r["outcome"] for r in report["cases"]["rows"]], ["unsupported"] * 3
        )
        self.assertEqual(report["decision"], "incomplete_or_failed")
        no_roots, no_roots_status = check.audit(
            self.compiler, source, None, self.scratch, True
        )
        self.assertEqual(no_roots_status, 3)
        self.assertEqual(no_roots["cases"]["status"], "not_requested")
        full = check.review.encode(report)
        receipt = self.work / "audit.json"
        receipt.write_bytes(full)
        replay = self.cli(source, roots, "--strict", "--verify", str(receipt))
        self.assertEqual(replay.returncode, 3, replay.stderr)
        self.assertEqual(replay.stdout, full)
        summary = json.loads(check.brief(report, 4096))
        minimum = len(check.review.encode(dict(summary, rows=[], omitted=3)))
        brief = self.cli(
            source, roots, "--strict", "--verify", str(receipt), "--brief", str(minimum)
        )
        self.assertEqual(brief.returncode, 3, brief.stderr)
        data = json.loads(brief.stdout)
        self.assertLessEqual(len(brief.stdout), minimum)
        self.assertEqual(data["full_sha256"], check.review.digest(full))
        self.assertEqual(data["case_counts"], {"unsupported": 3})
        self.assertEqual((data["rows"], data["omitted"]), ([], 3))
        self.assertEqual(data["decision"], "incomplete_or_failed")
        source.write_bytes(original + b"\n// drift\n")
        changed = self.cli(source, roots, "--strict", "--verify", str(receipt))
        self.assertEqual(changed.returncode, 1)
        self.assertEqual(changed.stdout, b"")
        source.write_bytes(original)
        roots.write_text('["app.main"]\n')
        changed = self.cli(source, roots, "--strict", "--verify", str(receipt))
        self.assertEqual(changed.returncode, 1)
        self.assertEqual(changed.stdout, b"")
        self.assertEqual(CALENDAR.read_bytes(), original)

    def test_requires_only_inventory_is_not_a_passed_case(self):
        source = self.work / "requires.spx"
        source.write_text("""module probe;
@id("probe.requires") fn requires_only(x: i64) -> i64 requires x > 0 { x }
@id("app.main") fn main() -> i64 { 0 }
""")
        roots = self.work / "roots.json"
        roots.write_text('["probe.requires", "app.main"]\n')
        report, status = check.audit(self.compiler, source, roots, self.scratch, True)
        self.assertEqual(status, 3)
        self.assertEqual(report["check"]["status"], "accepted")
        self.assertEqual(report["inventory"]["status"], "complete")
        self.assertEqual(report["inventory"]["contracted"], 1)
        self.assertEqual(report["inventory"]["requires_contracts"], 1)
        self.assertEqual(report["inventory"]["ensures_contracts"], 0)
        self.assertEqual(report["contract_evidence"], "not_requested")
        self.assertEqual(
            [r["outcome"] for r in report["cases"]["rows"]],
            ["unsupported", "unsupported"],
        )
        self.assertEqual(report["decision"], "incomplete_or_failed")

    def test_reached_contracts_distinguish_skipped_and_failed(self):
        source = self.work / "reached.spx"
        roots = self.work / "roots.json"
        roots.write_text('["test.run"]\n')
        prefix = """module probe;
@id("test.helper") fn helper(x: i64) -> i64 requires x > 0 { x }
@id("test.run") fn run() -> i64 ensures result == 1 { helper(1) }
@id("app.main") fn main() -> i64 { 0 }
"""
        source.write_text(prefix)
        report, status = check.audit(
            self.compiler, source, roots, self.scratch, True, reached=True
        )
        self.assertEqual(status, 0)
        self.assertEqual(report["reached"]["status"], "complete")
        self.assertEqual(report["reached"]["total_obligations"], 2)
        cli = self.cli(source, roots, "--strict", "--reached")
        self.assertEqual(cli.returncode, 0, cli.stderr)
        receipt = self.work / "reached.json"
        receipt.write_bytes(cli.stdout)
        replay = self.cli(
            source, roots, "--strict", "--reached", "--verify", str(receipt)
        )
        self.assertEqual(replay.returncode, 0, replay.stderr)
        self.assertEqual(replay.stdout, cli.stdout)
        value_flag = subprocess.run(
            [
                str(self.compiler),
                "interpret",
                str(source),
                "--function",
                "test.run",
                "--arg",
                "--contract-trace",
            ],
            capture_output=True,
            timeout=60,
        )
        self.assertNotEqual(value_flag.returncode, 0)
        self.assertNotIn(b"semaprax.contract-trace.v1", value_flag.stdout)
        string_route = subprocess.run(
            [
                str(self.compiler),
                "interpret-strings",
                str(source),
                "--function",
                "test.run",
                "--contract-trace",
            ],
            capture_output=True,
            timeout=60,
        )
        limited = subprocess.run(
            [
                str(self.compiler),
                "interpret",
                str(source),
                "--function",
                "test.run",
                "--contract-trace",
                "--max-bytes",
                "2048",
            ],
            capture_output=True,
            timeout=60,
        )
        self.assertEqual(limited.returncode, 0, limited.stderr)
        self.assertLessEqual(len(limited.stdout), 2048)
        self.assertEqual(json.loads(limited.stdout)["dropped"], 2)

        # The same valid trace is incomplete when the audit's transport
        # budget cannot retain either clause.
        run = check.run_command

        def bounded(args, *rest, **kwargs):
            if "--contract-trace" in args:
                args = [*args[:-1], "2048"]
            return run(args, *rest, **kwargs)

        with patch.object(check, "run_command", side_effect=bounded):
            partial, status = check.audit(
                self.compiler, source, roots, self.scratch, True, reached=True
            )
        self.assertEqual(status, 3)
        self.assertEqual(partial["reached"]["rows"][0]["status"], "truncated")
        self.assertEqual(
            json.loads(check.brief(partial, 4096))["reached"]["event_counts"][
                "dropped"
            ],
            2,
        )
        self.assertEqual(string_route.returncode, 2)
        self.assertEqual(string_route.stdout, b"")
        long_id = subprocess.run(
            [
                str(self.compiler),
                "interpret",
                str(source),
                "--function",
                "x" * 513,
                "--contract-trace",
            ],
            capture_output=True,
            timeout=60,
        )
        self.assertNotEqual(long_id.returncode, 0)
        self.assertEqual(long_id.stdout, b"")
        source.write_text(
            prefix + '@id("test.unused") fn unused() -> i64 ensures result == 0 { 0 }\n'
        )
        report, status = check.audit(
            self.compiler, source, roots, self.scratch, True, reached=True
        )
        self.assertEqual(status, 3)
        self.assertEqual(report["reached"]["passed_obligations"], 2)
        self.assertEqual(report["reached"]["total_obligations"], 3)
        self.assertEqual(
            [r["function"] for r in report["reached"]["unobserved"]], ["test.unused"]
        )
        self.assertEqual(
            json.loads(check.brief(report, 4096))["reached"]["unobserved_count"], 1
        )
        source.write_text(prefix.replace("helper(1)", "helper(0)"))
        report, status = check.audit(
            self.compiler, source, roots, self.scratch, True, reached=True
        )
        self.assertEqual(status, 3)
        self.assertEqual(
            json.loads(check.brief(report, 4096))["reached"]["event_counts"]["failed"],
            1,
        )
        self.assertEqual(
            [r["function"] for r in report["reached"]["unobserved"]], ["test.run"]
        )
        events = report["reached"]["rows"][0]["events"]
        self.assertEqual(
            [(e["function"], e["phase"], e["outcome"]) for e in events],
            [("test.helper", "requires", "failed")],
        )

    def test_zero_argument_return_and_failed_postcondition(self):
        source = self.work / "cases.spx"
        source.write_text("""module probe;
@id("test.pass") fn pass_case() -> i64 ensures result == 42 { 42 }
@id("test.fail") fn fail_case() -> i64 ensures result == 42 { 41 }
@id("app.main") fn main() -> i64 { 0 }
""")
        roots = self.work / "roots.json"
        roots.write_text('["test.pass"]\n')
        passed, passed_status = check.audit(
            self.compiler, source, roots, self.scratch, True
        )
        self.assertEqual(passed_status, 0)
        self.assertEqual(passed["cases"]["rows"][0]["outcome"], "returned")
        self.assertEqual(passed["proof"], "not_requested_or_established")
        roots.write_text('["test.pass", "test.fail"]\n')
        mixed, mixed_status = check.audit(
            self.compiler, source, roots, self.scratch, True
        )
        self.assertEqual(mixed_status, 3)
        self.assertEqual(
            {row["id"]: row["outcome"] for row in mixed["cases"]["rows"]},
            {"test.pass": "returned", "test.fail": "postcondition_failed"},
        )
        summary = json.loads(check.brief(mixed, 4096))
        self.assertEqual(
            summary["case_counts"], {"returned": 1, "postcondition_failed": 1}
        )
        self.assertEqual(summary["decision"], "incomplete_or_failed")


if __name__ == "__main__":
    unittest.main()
