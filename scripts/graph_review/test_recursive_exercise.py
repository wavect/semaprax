"""Opt-in recursive scalar and ranked record exercise CLI regression."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
SPX = os.environ.get("SPX", "")
SOLVER = str(Path(sys.executable).absolute())
SCALAR = """module countdown;
@id("countdown.down") fn down(n:i64)->i64
    requires n >= 0
    ensures result == 0
{ if n == 0 { 0 } else { down(n - 1) } }
@id("countdown.main") fn main()->i64 ensures result == 0 { down(2) }
"""
RECORD = (HERE / "record-mutual.spx").read_text()
RANKS = (
    "--record-rank",
    "walk.left",
    "walk.remaining",
    "--record-rank",
    "walk.right",
    "walk.remaining",
)


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and local z3-solver required",
)
class RecursiveExercise(unittest.TestCase):
    def test_disagreement_and_limits(self):
        sys.path.insert(0, str(HERE))
        self.addCleanup(sys.path.pop, 0)
        import compiler_verify
        import exercise_induction
        import regression

        with tempfile.TemporaryDirectory() as work:
            source = Path(work) / "input.spx"
            source.write_text(SCALAR)

            def verify():
                code, wire = compiler_verify.verify(
                    Path(SPX), source, "full", exercise_limit=8, strict_coverage=True
                )
                return code, json.loads(wire)

            select = exercise_induction.select

            def wrong(nodes, node, quota, probes=None):
                # Fault injected only in the model's predicted result. Start at
                # eight. All positive inputs reproduce the same discrepancy.
                if node["id"] == "countdown.down" and probes is None:
                    probes = [["8"]]
                cases, reason = select(nodes, node, quota, probes)
                for case in cases:
                    if case["args"] and int(case["args"][0]) > 0:
                        case["expected"] = "123"
                return cases, reason

            with patch.object(exercise_induction, "select", side_effect=wrong):
                code, report = verify()
            self.assertEqual(code, 3)
            self.assertEqual(report["analysis"]["status"], "proved")
            mismatch = report["exercise"]["contradiction"]
            self.assertEqual(mismatch["args"], ["8"])
            reduced = mismatch["reduction"]["reduced"]
            self.assertEqual(reduced["args"], ["1"])
            self.assertEqual(reduced["expected"], "123")
            self.assertEqual(reduced["actual"]["value"], "0")
            self.assertEqual(report["exercise"]["executions"], 3)
            self.assertEqual(source.read_text(), SCALAR)
            with patch.object(
                regression,
                "evaluate",
                side_effect=subprocess.TimeoutExpired("interpret", 60),
            ):
                code, interrupted = verify()
            self.assertEqual(code, 4)
            self.assertEqual(interrupted["analysis"], report["analysis"])
            self.assertTrue(
                all(
                    r["reason"] == "timeout"
                    for r in interrupted["exercise"]["functions"]
                )
            )

            # A narrow, nonrecursive member of a recursive module still
            # needs the domain witness when no ordinary boundary qualifies.
            source.write_text(
                SCALAR
                + """
@id("bounded.narrow") fn narrow(x:i64)->i64
    requires x == 412345
    ensures result == x
{ x }
"""
            )
            code, report = verify()
            self.assertEqual(code, 0, report["exercise"])
            narrow = next(
                r
                for r in report["exercise"]["functions"]
                if r["id"] == "bounded.narrow"
            )
            self.assertEqual(narrow["cases"][0]["args"], ["412345"])
            self.assertEqual(narrow["cases"][0]["origin"], "solver")

    def test_recursive_exercise_and_replay(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            source, receipt = root / "input.spx", root / "full.json"

            def run(text, code, limit, *extra):
                source.write_text(text)
                result = subprocess.run(
                    [
                        SPX,
                        "verify",
                        "--contracts",
                        str(source),
                        "--solver",
                        SOLVER,
                        "--scratch",
                        str(root),
                        "--exercise",
                        "--exercise-limit",
                        str(limit),
                        "--strict-coverage",
                        "--full",
                        *map(str, extra),
                    ],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(
                    result.returncode, code, (result.stdout[-1000:], result.stderr)
                )
                if code == 2:
                    self.assertEqual(result.stdout, b"")
                    return None, None
                return result.stdout, json.loads(result.stdout)

            with self.subTest(profile="scalar"):
                self.scalar(run, receipt)
            with self.subTest(profile="record"):
                self.record(run, receipt)
            with self.subTest(profile="variant"):
                self.variant(run, receipt)

    def scalar(self, run, receipt):
        raw, report = run(SCALAR, 0, 6)
        self.assertEqual(report["status"], "proved")
        self.assertEqual(report["analysis"]["status"], "proved")
        self.assertEqual(report["exercise"]["status"], "passed")
        rows = {r["id"]: r for r in report["exercise"]["functions"]}
        down = rows["countdown.down"]
        self.assertEqual(down["status"], "passed")
        self.assertTrue({"0", "1"} <= {case["args"][0] for case in down["cases"]})
        for row in rows.values():
            for case in row["cases"]:
                self.assertEqual(case["actual"]["value"], case["expected"])
        receipt.write_bytes(raw)
        replay, _ = run(SCALAR, 0, 6, "--replay", receipt)
        self.assertEqual(replay, raw)
        _, partial = run(SCALAR, 4, 1)
        self.assertEqual(partial["status"], "incomplete")
        self.assertEqual(partial["analysis"]["status"], "proved")
        self.assertEqual(partial["exercise"]["status"], "partial")

    def record(self, run, receipt):
        raw, record = run(RECORD, 0, 6, *RANKS)
        self.assertEqual(record["status"], "proved")
        self.assertEqual(record["exercise"]["status"], "passed")
        rows = {r["id"]: r for r in record["exercise"]["functions"]}
        for id in ("walk.left", "walk.right"):
            self.assertEqual(rows[id]["status"], "passed")
            self.assertTrue(rows[id]["cases"])
            for case in rows[id]["cases"]:
                self.assertEqual(
                    {field["id"] for field in case["fields"]},
                    {"walk.position", "walk.remaining", "walk.flag"},
                )
                self.assertEqual(case["actual"]["value"], case["expected"])
        receipt.write_bytes(raw)
        replay, _ = run(RECORD, 0, 6, *RANKS, "--replay", receipt)
        self.assertEqual(replay, raw)
        _, partial = run(RECORD, 4, 1, *RANKS)
        self.assertEqual(partial["status"], "incomplete")
        self.assertEqual(partial["exercise"]["status"], "partial")

        self.assertTrue(
            any(c["origin"] == "field_boundary" for c in rows["walk.left"]["cases"])
        )
        # A different field order or identity must not replay.
        record["exercise"]["functions"][0]["cases"][0]["fields"][0]["id"] = "walk.flag"
        receipt.write_text(
            json.dumps(record, sort_keys=True, separators=(",", ":")) + "\n"
        )
        run(RECORD, 2, 6, *RANKS, "--replay", receipt)

    def variant(self, run, receipt):
        source = (HERE / "variant-induction.spx").read_text()
        # The static proof covers 64 recursive calls. The bounded exercise
        # model should report its own limit separately from a contradiction.
        _, limited = run(source, 4, 6, "--variant-induction")
        self.assertEqual(limited["analysis"]["status"], "proved")
        rows = {r["id"]: r for r in limited["exercise"]["functions"]}
        self.assertEqual(rows["app.main"]["reason"], "depth_limit")
        self.assertIsNone(limited["exercise"]["contradiction"])
        source = source.replace("count: 64", "count: 3")
        raw, report = run(source, 0, 6, "--variant-induction")
        self.assertEqual(report["analysis"]["engine"], "variant_induction")
        tested = next(
            r for r in report["exercise"]["functions"] if r["id"] == "clock.down"
        )
        self.assertEqual(
            {c["args"][0]["case"] for c in tested["cases"]},
            {"clock.tick", "clock.idle"},
        )
        for case in tested["cases"]:
            self.assertIs(case["exact_variant_match"], True)
            self.assertEqual(case["expected"]["variant"], "clock.type")
            self.assertEqual(case["expected"]["case"], case["args"][0]["case"])
            expected = (
                {"clock.count": "0"} if case["expected"]["case"] == "clock.tick" else {}
            )
            self.assertEqual(case["expected"]["fields"], expected)
        receipt.write_bytes(raw)
        replay, _ = run(source, 0, 6, "--variant-induction", "--replay", receipt)
        self.assertEqual(replay, raw)
        run(source, 2, 6, "--variant-induction", "--variant-induction")


if __name__ == "__main__":
    unittest.main()
