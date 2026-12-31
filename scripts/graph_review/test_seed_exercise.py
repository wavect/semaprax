"""Opt-in seeded contract-exercise CLI replay and coverage regression."""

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
SOLVER = str(Path(sys.executable).absolute())
SOURCE = """module seed;
@id("seed.identity") fn identity(x:i64)->i64 ensures result == x { x }
@id("seed.narrow") fn narrow(x:i64)->i64
    requires x == 123456789
    ensures result == x
{ identity(x) }
@id("seed.main") fn main()->i64 ensures result == 123456789 { narrow(123456789) }
"""
RECORD = """module textproof;
@id("textproof.doc") record Doc { @id("textproof.title") title: Option<string>, }
@id("textproof.check") fn check(d: own Doc) -> bool
    ensures result == true
{
    match own d {
        Doc { title } => match own title {
            Some(text) => string_starts_with(text, ""),
            None => true,
        },
    }
}
@id("app.main") fn main() -> i64 { 0 }
"""


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and local z3-solver required",
)
class SeedExercise(unittest.TestCase):
    def test_only_interior_prediction_is_wrong(self):
        sys.path.insert(0, str(Path(__file__).resolve().parent))
        self.addCleanup(sys.path.pop, 0)
        import compiler_verify
        import exercise_inputs
        import exercise_sampling

        select = exercise_inputs.select

        def faulty(*args, **kwargs):
            cases = select(*args, **kwargs)
            for case in cases:
                if case["args"] == ["37"]:
                    case["expected"] = "38"
            return cases

        with tempfile.TemporaryDirectory() as work:
            source = Path(work) / "input.spx"
            source.write_text(SOURCE)

            def run(**kwargs):
                code, wire = compiler_verify.verify(
                    Path(SPX),
                    source,
                    "full",
                    exercise_limit=12,
                    strict_coverage=True,
                    **kwargs,
                )
                return code, json.loads(wire)

            # Force an interior candidate, after proof. Leave the source,
            # preconditions, interpreter, and all boundary predictions alone.
            table = (37).to_bytes(8, "little") * (128 * 32 * 8)
            with (
                patch.object(exercise_inputs, "select", side_effect=faulty),
                patch.object(exercise_sampling, "read", return_value=table),
            ):
                code, boundary = run()
                self.assertEqual(code, 0)
                code, result = run(exercise_seed=7)
            self.assertEqual(code, 3)
            self.assertEqual(result["analysis"], boundary["analysis"])
            self.assertEqual(result["analysis"]["status"], "proved")
            exercise = result["exercise"]
            self.assertEqual(exercise["status"], "contradicted")
            self.assertEqual(exercise["executions"], 3)
            failure = exercise["contradiction"]
            self.assertEqual(failure["origin"], "seeded")
            self.assertEqual(failure["args"], ["37"])
            self.assertEqual(failure["expected"], "38")
            self.assertEqual(failure["actual"]["value"], "37")

    def test_seeded_cases_replay_and_refusals(self):
        with tempfile.TemporaryDirectory(prefix="seed-exercise-") as work:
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
                        SOLVER,
                        "--scratch",
                        str(root),
                        *map(str, extra),
                    ],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(out.returncode, code, (out.stdout[-1000:], out.stderr))
                if code == 2:
                    self.assertEqual(out.stdout, b"")
                    return None, None
                return out.stdout, json.loads(out.stdout)

            flags = (
                "--exercise",
                "--exercise-seed",
                "7",
                "--exercise-limit",
                "32",
                "--strict-coverage",
                "--full",
            )
            raw, report = run(SOURCE, 0, *flags)
            self.assertEqual(report["status"], "proved")
            exercise = report["exercise"]
            self.assertEqual(exercise["status"], "passed")
            self.assertEqual(exercise["seed"], "7")
            self.assertRegex(exercise["draws"], r"^sha256:[0-9a-f]{64}$")
            self.assertLessEqual(exercise["executions"], 32)
            self.assertEqual(
                exercise["executions"],
                sum(len(r["cases"]) for r in exercise["functions"]),
            )
            self.assertEqual(exercise["sampling"], "property-splitmix64-v1")
            rows = {r["id"]: r for r in exercise["functions"]}
            identity = rows["seed.identity"]["cases"]
            self.assertTrue(any(c["origin"] == "boundary" for c in identity))
            seeded = [c["args"][0] for c in identity if c["origin"] == "seeded"]
            self.assertGreaterEqual(len(set(seeded)), 2)
            self.assertEqual(len(identity), len({tuple(c["args"]) for c in identity}))
            self.assertEqual([c["args"] for c in identity[:2]], [["0"], ["1"]])
            for case in identity:
                self.assertEqual(case["args"][0], case["expected"])
                self.assertEqual(case["actual"]["value"], case["expected"])
            narrow = rows["seed.narrow"]["cases"]
            self.assertTrue(
                any(
                    c["origin"] == "solver"
                    and c["args"] == ["123456789"]
                    and c["expected"] == "123456789"
                    for c in narrow
                )
            )
            receipt.write_bytes(raw)
            replay, _ = run(SOURCE, 0, *flags, "--replay", receipt)
            self.assertEqual(replay, raw)
            changed_flags = (
                "--exercise",
                "--exercise-seed",
                "8",
                "--exercise-limit",
                "32",
                "--strict-coverage",
                "--full",
            )
            run(SOURCE, 2, *changed_flags, "--replay", receipt)
            _, changed = run(SOURCE, 0, *changed_flags)
            changed_cases = next(
                r
                for r in changed["exercise"]["functions"]
                if r["id"] == "seed.identity"
            )["cases"]
            self.assertNotEqual(
                seeded, [c["args"][0] for c in changed_cases if c["origin"] == "seeded"]
            )

            for options in [
                ("--exercise-seed", "7"),
                ("--exercise", "--exercise-seed", "-1"),
                ("--exercise", "--exercise-seed", "01"),
                ("--exercise", "--exercise-seed", "18446744073709551616"),
                ("--exercise", "--exercise-seed", "word"),
                ("--exercise", "--exercise-seed", "7", "--exercise-seed", "8"),
            ]:
                run(SOURCE, 2, *options)

            # Optional text now exercises both constructors. A domain whose
            # first possible text exceeds the witness cap must still fail strict.
            _, admitted = run(RECORD, 0, *flags)
            row = next(
                r
                for r in admitted["exercise"]["functions"]
                if r["id"] == "textproof.check"
            )
            self.assertEqual(row["status"], "passed")
            self.assertEqual(
                {c["fields"][0]["value"]["case"] for c in row["cases"]},
                {"core.option.none", "core.option.some"},
            )
            over_limit = """module plain;
@id("plain.row") record Row { @id("plain.text") value: string, }
@id("plain.size") fn size(d: own Row) -> i64
  requires string_len(d.value) == 257
  ensures result == 257
{ match own d { Row { value } => string_len(value), } }
@id("app.main") fn main() -> i64 { 0 }
"""
            _, skipped = run(over_limit, 4, *flags)
            self.assertEqual(skipped["analysis"]["status"], "proved")
            self.assertEqual(skipped["exercise"]["status"], "partial")
            row = next(
                r for r in skipped["exercise"]["functions"] if r["id"] == "plain.size"
            )
            self.assertEqual(row["status"], "skipped")
            self.assertEqual(row["reason"], "unsupported_text_bound")
            self.assertEqual(row["cases"], [])


if __name__ == "__main__":
    unittest.main()
