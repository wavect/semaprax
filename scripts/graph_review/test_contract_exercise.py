"""Opt-in end-to-end checked contract exercise and replay."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

SPX = os.environ.get("SPX", "")
SOLVER = Path(sys.executable).absolute()
SOURCE = """module exercise;
@id("exercise.identity") fn identity(x:i64)->i64
    ensures result == x
{ x }
@id("exercise.flag") fn flag(x:bool)->bool
    ensures result == x
{ x }
@id("exercise.narrow") fn narrow(x:i64)->i64
    requires x == 123456789
    ensures result == x
{ identity(x) }
@id("exercise.main") fn main()->i64
    ensures result == 123456789
{ narrow(123456789) }
"""


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and local z3-solver required",
)
class ContractExercise(unittest.TestCase):
    def test_exercise_replay_limits_and_refusals(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            source, receipt = root / "input.spx", root / "full.json"

            def run(text, code, *extra):
                source.write_text(text)
                out = subprocess.run(
                    [
                        SPX,
                        "verify",
                        "--contracts",
                        str(source),
                        "--solver",
                        str(SOLVER),
                        "--scratch",
                        str(root),
                        *map(str, extra),
                    ],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(out.returncode, code, (out.stdout[-840:], out.stderr))
                if code == 2:
                    self.assertEqual(out.stdout, b"")
                    return None, None
                return out.stdout, json.loads(out.stdout)

            raw, report = run(
                SOURCE, 0, "--exercise", "--exercise-limit", "128", "--full"
            )
            self.assertEqual(report["schema"], "semaprax.contract-exercise.v1")
            self.assertEqual(report["status"], "proved")
            self.assertEqual(report["analysis"]["status"], "proved")
            self.assertEqual(report["exercise"]["status"], "passed")
            rows = {r["id"]: r for r in report["exercise"]["functions"]}
            for id in (
                "exercise.identity",
                "exercise.flag",
                "exercise.narrow",
                "exercise.main",
            ):
                self.assertEqual(rows[id]["status"], "passed")
                self.assertTrue(rows[id]["cases"])
                for case in rows[id]["cases"]:
                    self.assertTrue(all(isinstance(arg, str) for arg in case["args"]))
                    self.assertIsInstance(case["expected"], str)
                    self.assertIn(case["origin"], ("boundary", "solver"))
            self.assertTrue(
                any(
                    c["origin"] == "boundary"
                    for c in rows["exercise.identity"]["cases"]
                )
            )
            self.assertEqual(
                {c["args"][0] for c in rows["exercise.flag"]["cases"]},
                {"false", "true"},
            )
            self.assertTrue(
                any(
                    c["args"] == ["123456789"]
                    and c["expected"] == "123456789"
                    and c["origin"] == "solver"
                    for c in rows["exercise.narrow"]["cases"]
                )
            )
            self.assertEqual(
                {c["args"][0] for c in rows["exercise.identity"]["cases"]},
                {"0", "1", "-1", str(-(1 << 63)), str((1 << 63) - 1)},
            )
            for row in rows.values():
                for case in row["cases"]:
                    self.assertEqual(case["expected"], case["actual"]["value"])
            receipt.write_bytes(raw)
            replay, _ = run(
                SOURCE,
                0,
                "--exercise",
                "--exercise-limit",
                "128",
                "--full",
                "--replay",
                receipt,
            )
            self.assertEqual(replay, raw)
            run(
                SOURCE + "\n",
                2,
                "--exercise",
                "--exercise-limit",
                "128",
                "--replay",
                receipt,
            )

            _, partial = run(
                SOURCE,
                4,
                "--exercise",
                "--strict-coverage",
                "--exercise-limit",
                "1",
                "--full",
            )
            self.assertEqual(partial["status"], "incomplete")
            self.assertEqual(partial["analysis"]["status"], "proved")
            self.assertEqual(partial["exercise"]["status"], "partial")
            self.assertTrue(
                any(
                    row["status"] == "skipped"
                    for row in partial["exercise"]["functions"]
                )
            )

            _, sparse = run(SOURCE, 0, "--exercise", "--exercise-limit", "1")
            self.assertEqual(sparse["schema"], "semaprax.contract-exercise-summary.v1")
            self.assertEqual(sparse["exercise"]["status"], "partial")
            self.assertEqual(sparse["exercise"]["executions"], 1)
            self.assertEqual(sparse["exercise"]["covered"], 1)
            self.assertTrue(
                any(
                    row.get("reason") == "case_limit"
                    for row in sparse["exercise"]["functions"]
                )
            )
            empty = SOURCE.replace(
                "requires x == 123456789", "requires x == 11 && x != 11"
            ).replace("{ narrow(123456789) }", "{ 123456789 }")
            _, unproved = run(empty, 4, "--exercise", "--full")
            narrow = next(
                r
                for r in unproved["exercise"]["functions"]
                if r["id"] == "exercise.narrow"
            )
            self.assertEqual(
                (narrow["status"], narrow["reason"], narrow["cases"]),
                ("skipped", "empty_domain", []),
            )

            generic = """module generic;
@id("g.id") fn keep<T>(x:T)->T ensures result == x { x }
@id("g.main") fn main()->i64 ensures result == 9 { if keep<bool>(true) { keep<i64>(9) } else { 0 } }
"""
            _, exercised = run(generic, 0, "--exercise", "--strict-coverage", "--full")
            instances = [
                r for r in exercised["exercise"]["functions"] if "wrapper_suffix" in r
            ]
            self.assertEqual({r["return_type"] for r in instances}, {"i64", "bool"})
            self.assertTrue(all(r["status"] == "passed" for r in instances))
            for options in [
                ("--exercise", "--list-laws"),
                ("--exercise", "--exercise"),
                ("--exercise", "--strict-coverage", "--strict-coverage"),
                ("--exercise-limit", "0", "--exercise"),
                ("--exercise-limit", "129", "--exercise"),
                ("--exercise-limit", "garbage", "--exercise"),
                ("--exercise-limit", "2"),
                ("--strict-coverage",),
            ]:
                run(SOURCE, 2, *options)

    def test_controlled_disagreement_preserves_static_proof_and_real_execution(self):
        sys.path.insert(0, str(Path(__file__).resolve().parent))
        self.addCleanup(sys.path.pop, 0)
        import compiler_verify
        import exercise_inputs
        import regression

        select = exercise_inputs.select

        def wrong_result(*args):
            cases = select(*args)
            # Change only the model prediction after proof. The actual
            # interpreter still runs against the untouched checked source.
            cases[0]["expected"] = "42"
            return cases

        with tempfile.TemporaryDirectory() as work:
            source = Path(work) / "input.spx"
            source.write_text(
                'module m; @id("m.main") fn main()->i64 ensures result == 41 { 41 }'
            )

            def verify(projection, strict=False):
                code, raw = compiler_verify.verify(
                    Path(SPX),
                    source,
                    projection,
                    exercise_limit=2,
                    strict_coverage=strict,
                )
                return code, json.loads(raw)

            with patch.object(exercise_inputs, "select", side_effect=wrong_result):
                code, report = verify("full")
                self.assertEqual(code, 3)
                self.assertEqual(report["analysis"]["status"], "proved")
                self.assertEqual(report["exercise"]["status"], "contradicted")
                failure = report["exercise"]["contradiction"]
                self.assertEqual(
                    (failure["selector"], failure["args"], failure["expected"]),
                    ("m.main", [], "42"),
                )
                self.assertEqual(failure["actual"]["value"], "41")
                code, compact = verify("summary")
                self.assertEqual(code, 3)
                self.assertEqual(compact["exercise"]["contradiction"], failure)
            with patch.object(
                regression,
                "evaluate",
                return_value=dict(
                    interpreter="test", outcome=dict(kind="fuel_exhausted")
                ),
            ):
                code, report = verify("summary", True)
                self.assertEqual(code, 4)
                self.assertEqual(report["exercise"]["status"], "partial")
                self.assertEqual(
                    report["exercise"]["functions"][0]["reason"], "fuel_exhausted"
                )


if __name__ == "__main__":
    unittest.main()
