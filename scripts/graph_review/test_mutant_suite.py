"""Finite minimum coverage and opt-in live mutation witness checks."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

Z3 = importlib.util.find_spec("z3") is not None
if Z3:
    import z3
    import mutant_suite as ms
SPX = os.environ.get("SPX")


@unittest.skipUnless(Z3, "requires z3")
class SuiteTests(unittest.TestCase):
    def test_shared_and_distinct_minimum(self):
        shared = [["kill", "kill"], ["kill", "same"]]
        self.assertEqual(ms.suite(shared, 2)["selected"], [0])
        distinct = [["kill", "same"], ["same", "kill"]]
        self.assertEqual(ms.suite(distinct, 2)["selected"], [0, 1])
        self.assertEqual(ms.suite([["same", "inconclusive"]], 1)["covered"], [])

    def test_unknown_solver_is_not_killed(self):
        class Terms:
            args = [z3.Bool("x")]
            pre = []
            body = (z3.Bool("x"), z3.BoolVal(True))

        with (
            patch.object(ms.body_terms, "lower", return_value=Terms()),
            patch.object(ms.body_proof, "_check", return_value=("unknown", None)),
        ):
            self.assertEqual(ms.solve({}, {}), ("unknown", None, 1))

    def test_invalid_confirmation_is_a_refusal(self):
        class Terms:
            args = [z3.Bool("x")]
            pre = []
            body = (z3.Bool("x"), z3.BoolVal(True))

        with (
            patch.object(ms.body_terms, "lower", return_value=Terms()),
            patch.object(
                ms.body_proof,
                "_check",
                side_effect=[("sat", ["true"]), ("unsat", None)],
            ),
            self.assertRaisesRegex(ValueError, "unconfirmed"),
        ):
            ms.solve({}, {})

    def test_candidate_limit_refuses(self):
        with self.assertRaises(ValueError):
            ms.run(
                Path("/compiler"),
                Path("/source"),
                "f",
                [("a", Path("/a"))] * 9,
                Path("/"),
            )


@unittest.skipUnless(SPX and Path(SPX).is_absolute() and Z3, "requires SPX and z3")
class Live(unittest.TestCase):
    def test_distinct_inputs_and_cross_coverage(self):
        source = """module demo;
@id("demo.f") fn f(x: i64) -> i64 requires x == 0 || x == 1 ensures true { x }
@id("app.main") fn main() -> i64 ensures result == 0 { 0 }
"""
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            before = root / "before.spx"
            before.write_text(source)
            candidates = []
            for n in (2, 1, 0):
                path = root / f"c{n}.spx"
                path.write_text(source.replace("{ x }", "{ " + str(n) + " }"))
                candidates.append((f"c{n}", path))
            result = ms.run(Path(SPX), before, "demo.f", candidates, root)
            self.assertEqual(result["status"], "covered")
            self.assertEqual(result["selection"]["selected"], [0, 1])
            self.assertEqual([r["arguments"] for r in result["matrix"]], [["1"], ["0"]])
            self.assertEqual(result["budget"]["executions"], 8)
            self.assertEqual(result["budget"]["solver_checks"], 6)
            self.assertEqual(
                [r["observations"][2]["classification"] for r in result["matrix"]],
                ["changed_return"] * 2,
            )

    def test_shared_witness_invalid_candidate_and_replay(self):
        source = """module demo;
@id("demo.f") fn f(x: i64) -> i64 requires x == 1 ensures true { x }
@id("app.main") fn main() -> i64 ensures result == 0 { 0 }
"""
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            before, a, b, invalid = [
                root / n for n in ("before.spx", "a.spx", "b.spx", "invalid.spx")
            ]
            before.write_text(source)
            a.write_text(source.replace("{ x }", "{ 0 }"))
            b.write_text(source.replace("{ x }", "{ 2 }"))
            invalid.write_text(
                source.replace("ensures true { x }", "ensures false { 0 }")
            )
            cmd = [
                sys.executable,
                "-I",
                "-B",
                str(Path(ms.__file__)),
                "--compiler",
                SPX,
                "--baseline",
                str(before),
                "--target",
                "demo.f",
                "--scratch",
                str(root),
                "--candidate",
                "a=" + str(a),
                "--candidate",
                "b=" + str(b),
            ]
            first = subprocess.run(cmd, capture_output=True, timeout=180)
            self.assertEqual(first.returncode, 0, first.stderr)
            report = json.loads(first.stdout)
            self.assertEqual(len(report["selection"]["selected"]), 1)
            self.assertEqual(report["selection"]["covered"], [0, 1])
            self.assertEqual(
                report["matrix"][report["selection"]["selected"][0]]["arguments"], ["1"]
            )
            limited = subprocess.run(
                cmd + ["--max-executions", "1", "--compact"],
                capture_output=True,
                timeout=180,
            )
            self.assertEqual(limited.returncode, 4, limited.stderr)
            view = json.loads(limited.stdout)
            self.assertEqual(view["budget"]["executions"], 1)
            self.assertTrue(
                all(c["observed"] == "untested" for c in view["candidates"])
            )
            short = subprocess.run(
                cmd + ["--compact", "--max-bytes", "1"],
                capture_output=True,
                timeout=180,
            )
            self.assertEqual(short.returncode, 2)
            self.assertEqual(short.stdout, b"")
            receipt = root / "receipt.json"
            receipt.write_bytes(first.stdout)
            again = subprocess.run(
                cmd + ["--verify", str(receipt)], capture_output=True, timeout=180
            )
            self.assertEqual(again.stdout, first.stdout)
            a.write_text(source.replace("{ x }", "{ 3 }"))
            stale = subprocess.run(
                cmd + ["--verify", str(receipt)], capture_output=True, timeout=180
            )
            self.assertEqual(stale.returncode, 2)
            self.assertEqual(stale.stdout, b"")
            other = subprocess.run(
                cmd + ["--candidate", "invalid=" + str(invalid)],
                capture_output=True,
                timeout=180,
            )
            self.assertEqual(other.returncode, 4, other.stderr)
            self.assertEqual(
                json.loads(other.stdout)["candidates"][2]["status"], "invalid"
            )
