"""Live tests use copies of the checked-in calculator Project on private scratch."""

from argparse import Namespace
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import session as debug  # noqa: E402

FIXTURE = HERE.parents[1] / "examples/calculator-project"


def fixture(directory, expr):
    source = directory / "src/app.spx"
    old = source.read_text()
    prefix = old.partition("fn main() -> i64")[0]
    source.write_text(prefix + "fn main() -> i64\n{\n    " + expr + "\n}\n")


def project(directory):
    shutil.copytree(FIXTURE, directory)
    return directory / "semaprax.toml"


def branch(flag):
    return f"if {flag} {{ add(19, 23) }} else {{ subtract(50, 8) }}"


class Live(unittest.TestCase):
    def setUp(self):
        td = tempfile.TemporaryDirectory()
        self.addCleanup(td.cleanup)
        self.root = Path(td.name)
        self.current = project(self.root / "run")
        self.base = project(self.root / "base")
        self.helper = Path(os.environ["SPX_PROJECT_CAPTURE"])

    def invoke(self, *args, refusal=None):
        p = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                HERE / "session.py",
                "--manifest",
                self.current,
                "--helper",
                self.helper,
                "--scratch",
                self.root,
                *args,
            ],
            capture_output=True,
            timeout=60,
        )
        if refusal:
            self.assertEqual(
                (p.returncode, p.stdout, p.stderr), (2, b"", refusal.encode() + b"\n")
            )
        else:
            self.assertEqual((p.returncode, p.stderr), (0, b""), p.stderr)
            return p.stdout

    def change(self, expression):
        fixture(self.current.parent, expression)

    def test_event_window_repeated_calls_and_phase(self):
        self.change("add(divide(10, 2), divide(12, 3))")
        full = json.loads(self.invoke("--full"))
        doc = json.loads(full["current"]["trace"])["payload"]
        self.assertEqual(doc["outcome"]["value"], "9")
        rows = doc["events"]
        visits = [
            r
            for r in rows
            if r["function_id"] == "calculator.divide" and r["phase"] == "requires"
        ]
        self.assertEqual(len(visits), 6)
        self.assertEqual(visits[0]["expression_id"], visits[3]["expression_id"])
        self.assertLess(visits[0]["index"], visits[3]["index"])
        focus = visits[3]["index"]
        view = json.loads(self.invoke("--focus", str(focus), "--radius", "1"))
        self.assertEqual(
            view["current"]["functions"]["calculator.divide"], [14, 1, 0, 6, 8, 0]
        )
        self.assertEqual([x[0] for x in view["window"]], [focus - 1, focus, focus + 1])
        self.assertEqual(view["window"][1][4], "requires")
        self.assertEqual(view["window"][1][8], "src/core.spx")
        self.assertNotIn("trace", view["current"])

    def test_branch_changed_same_outcome(self):
        fixture(self.base.parent, branch("true"))
        self.change(branch("false"))
        data = self.invoke("--baseline", self.base)
        comp = json.loads(data)["comparison"]
        self.assertFalse(comp["outcomeChanged"])
        event = comp["first"]
        self.assertTrue(event["before"][5].endswith(".then"))
        self.assertTrue(event["after"][5].endswith(".else"))
        self.assertNotIn(bytes(self.root), data)
        self.assertNotIn(b'"value"', data)
        print(f"branch comparison {len(data)} bytes, first event {event['index']}")

    def test_equal_and_result_only_change(self):
        fixture(self.base.parent, "add(19, 23)")
        for expression, changed in (("add(19, 23)", False), ("add(19, 24)", True)):
            self.change(expression)
            comp = json.loads(self.invoke("--baseline", self.base))["comparison"]
            self.assertIsNone(comp["first"])
            self.assertEqual(comp["outcomeChanged"], changed)

    def test_nested_failure_and_unequal_length(self):
        fixture(self.base.parent, "divide(8, 2)")
        self.change("divide(8, 0)")
        view = json.loads(self.invoke("--baseline", self.base))
        self.assertEqual(
            view["current"]["status"], ["language_failure", "semaprax.contract.v1", 1]
        )
        comp = view["comparison"]
        self.assertTrue(comp["outcomeChanged"])
        self.assertTrue(comp["fuelChanged"])
        self.assertIsNone(comp["first"]["after"])
        self.assertEqual(comp["first"]["index"], view["current"]["events"])
        self.assertEqual(comp["first"]["before"][4], "body")

    def test_fuel_truncation_and_invalid_ranges(self):
        doc = json.loads(self.invoke("--steps", "1"))
        self.assertEqual(doc["current"]["status"], ["fuel_exhausted"])
        self.invoke("--events", "2", refusal="trace-truncated")
        self.invoke("--focus", "99999", refusal="event-range")
        self.invoke("--radius", "9", "--focus", "0", refusal="window-limit")
        self.invoke("--steps", "0", refusal="limits")
        self.invoke("--max-bytes", "1", refusal="budget-exceeded")

    def test_live_test_role_and_budget(self):
        summary = self.invoke("--role", "test")
        live = json.loads(summary)
        self.assertEqual(live["current"]["entry"], "calculator.tests.main")
        self.assertEqual(live["current"]["functions"]["calculator.tests.main"][2], 6)
        self.assertEqual(
            self.invoke("--role", "test", "--max-bytes", str(len(summary))), summary
        )
        full = self.invoke("--role", "test", "--full")
        self.assertEqual(
            json.loads(full)["current"]["capture"], live["current"]["capture"]
        )
        view = self.invoke("--role", "test", "--focus", "2", "--radius", "1")
        print(
            f"test role bytes: summary {len(summary)}, focus {len(view)}, full {len(full)}"
        )

    def test_no_op_or_forged_replay_and_unvisited_source_drift(self):
        prior = self.root / "prior"
        original = self.invoke()
        prior.write_bytes(original)
        self.assertEqual(self.invoke("--verify", prior), original)
        for raw in (b"{", original + b"\n", original.replace(b"returned", b"failed")):
            prior.write_bytes(raw)
            self.invoke("--verify", prior, refusal="replay-mismatch")
        prior.write_bytes(original)
        test_source = self.current.parent / "src/tests.spx"
        test_source.write_text(
            test_source.read_text().replace("add(19, 23)", "add(18, 23)")
        )
        self.invoke("--verify", prior, refusal="replay-mismatch")
        test_source.write_bytes(test_source.read_bytes() + b"\n")
        self.invoke("--verify", prior, refusal="execution-refused")

    def test_full_replay_pins_outcome_and_limits(self):
        full = self.invoke("--full")
        saved = self.root / "report"
        saved.write_bytes(full)
        self.assertEqual(full, self.invoke("--full", "--verify", saved))
        self.invoke(
            "--full", "--steps", "99999", "--verify", saved, refusal="replay-mismatch"
        )
        self.invoke("--verify", saved, refusal="replay-mismatch")
        self.invoke(
            "--full", "--verify", saved, "--role", "test", refusal="replay-mismatch"
        )
        result = json.loads(full)
        self.assertEqual(
            json.loads(result["current"]["trace"])["payload"]["outcome"]["value"], "42"
        )

    def test_skipped_call_and_edges(self):
        self.change("if true || divide(8, 0) == 1 { 1 } else { 0 }")
        row = json.loads(self.invoke("--focus", "0", "--radius", "1"))
        self.assertEqual(row["current"]["status"], ["returned"])
        self.assertNotIn("calculator.divide", row["current"]["functions"])
        self.assertEqual([x[0] for x in row["window"]], [0, 1])
        self.change("if false || divide(8, 0) == 1 { 1 } else { 0 }")
        row = json.loads(self.invoke())
        self.assertEqual(
            row["current"]["status"], ["language_failure", "semaprax.contract.v1", 1]
        )
        self.assertEqual(row["current"]["last"][3:5], ["calculator.divide", "requires"])

    def test_root_mismatch(self):
        self.base.write_text(
            self.base.read_text().replace('name = "calculator"', 'name = "unrelated"')
        )
        self.invoke("--baseline", self.base, refusal="incompatible-roots")

    def test_comparison_rechecks_live_trees(self):
        opts = Namespace(
            helper=self.helper,
            manifest=self.current,
            baseline=self.base,
            role="entry",
            scratch=self.root,
            full=False,
            focus=None,
            radius=0,
            steps=100000,
            events=4096,
            verify=None,
            max_bytes=8192,
        )
        original = debug.observe

        def drift(args, path):
            result = original(args, path)
            if path == self.base:
                self.change("add(1, 2)")
            return result

        with (
            patch.object(debug, "observe", drift),
            self.assertRaisesRegex(debug.Refusal, "source-drift"),
        ):
            debug.execute(opts)

    def test_bad_trace_and_absent_source(self):
        args = Namespace(
            helper=self.helper,
            role="entry",
            steps=100000,
            events=4096,
            scratch=self.root,
        )
        _, raw = debug.observe(args, self.current)
        with self.assertRaises(debug.Refusal):
            debug.decode(raw.replace(b"returned", b"returned2"), args)
        with self.assertRaises(debug.Refusal):
            debug.decode(raw.split(b"\n", 1)[1], args)
        (self.current.parent / "src/core.spx").unlink()
        self.invoke(refusal="execution-refused")


if __name__ == "__main__":
    unittest.main()
