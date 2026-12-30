"""Live verification of bounded symbolic affine countdowns."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
FIXTURE = HERE / "contracted-fold.spx"


def symbolic():
    return (
        FIXTURE.read_text()
        .replace("fold(seed: i64)", "fold(seed: i64, steps: i64)")
        .replace(
            "seed < 4294967296", "seed < 4294967296 && steps >= 0 && steps <= 16777216"
        )
        .replace("count = 12000000", "count = steps")
        .replace("fold(1)", "fold(1, 2)")
        .replace("fold(17)", "fold(17, 2)")
        .replace("2552465940", "19344")
    )


@unittest.skipUnless(
    os.environ.get("SPX") and importlib.util.find_spec("z3"), "SPX and Z3 required"
)
class LiveRuntimeFoldContracts(unittest.TestCase):
    def test_result_dependent_count(self):
        with tempfile.TemporaryDirectory() as work:
            proc = subprocess.run(
                [
                    sys.executable,
                    "-I",
                    "-B",
                    HERE / "verify_contracts.py",
                    "--compiler",
                    os.environ["SPX"],
                    "--scratch",
                    Path(work).resolve(),
                    "--source",
                    HERE / "runtime-fold.spx",
                ],
                capture_output=True,
                timeout=120,
            )
            self.assertEqual(proc.returncode, 0, (proc.stderr, proc.stdout[:1600]))
            report = json.loads(proc.stdout)
            self.assertEqual(report["engine"], "affine_calls")
            self.assertEqual(
                [
                    (row["id"], len(row["obligations"]), row["status"])
                    for row in report["functions"]
                ],
                [("folds.fold", 5, "proved"), ("folds.main", 3, "proved")],
            )

    def test_symbolic_counts_proof_and_replay(self):
        source = symbolic()
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            path, receipt = root / "input.spx", root / "receipt.json"

            def run(text, code, *extra):
                path.write_text(text)
                proc = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        HERE / "verify_contracts.py",
                        "--compiler",
                        os.environ["SPX"],
                        "--scratch",
                        root,
                        "--source",
                        path,
                        *map(str, extra),
                    ],
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(
                    proc.returncode, code, (proc.stderr, proc.stdout[-900:])
                )
                if not extra and code == 0:
                    receipt.write_bytes(proc.stdout)
                if code == 2:
                    self.assertEqual(proc.stdout, b"")
                    return None
                return json.loads(proc.stdout)

            report = run(source, 0)
            self.assertEqual(report["engine"], "affine_calls")
            self.assertEqual(report["status"], "proved")
            fold = next(row for row in report["functions"] if row["id"] == "folds.fold")
            self.assertEqual(fold["affine_fold"]["count_max"], "16777216")
            self.assertEqual(run(source, 0, "--verify", receipt), report)
            run(source + "\n", 2, "--verify", receipt)

            fixed = (
                source.replace("acc * 31 + count", "acc * 31 + 17")
                .replace("19344", "21396")
                .replace("fold(seed: i64, steps: i64)", "fold(steps: i64, seed: i64)")
                .replace("fold(1, 2)", "fold(2, 1)")
                .replace("fold(17, 2)", "fold(2, 17)")
                .replace(
                    "    let mut acc = seed;\n    let mut count = steps;",
                    "    let mut count = steps;\n    let mut acc = seed;",
                )
            )
            self.assertEqual(run(fixed, 0)["status"], "proved")

            failed = run(source.replace("19344", "19345"), 3)
            caller = next(
                row for row in failed["functions"] if row["id"] == "folds.main"
            )
            replay = next(o["replay"] for o in caller["obligations"] if "replay" in o)
            self.assertEqual(replay["failure"]["phase"], "ensures")
            self.assertEqual(replay["mode"], "interpreter_trace")
            # The comparison is always true for a residue. The argument
            # still violates the precondition during operand evaluation.
            bad_call = run(
                source.replace(
                    "result == 19344", "result == 19344 && 4294967296 > fold(1, -1)"
                ),
                3,
            )
            caller = next(
                row for row in bad_call["functions"] if row["id"] == "folds.main"
            )
            replay = next(o["replay"] for o in caller["obligations"] if "replay" in o)
            self.assertEqual(replay["failure"]["phase"], "requires")

            long = source.replace("fold(1, 2)", "fold(1, 12000000)").replace(
                "19344", "0"
            )
            caller = next(
                row for row in run(long, 4)["functions"] if row["id"] == "folds.main"
            )
            self.assertEqual(caller["obligations"][-1]["reason"], "fold replay limit")
            self.assertNotIn("replay", caller["obligations"][-1])

            for changed in (
                source.replace("steps >= 0", "steps >= -1"),
                source.replace("steps <= 16777216", "steps <= 16777217"),
                source.replace("count -= 1", "count -= 2"),
                source.replace("count = steps", "count = seed"),
                source.replace("acc * 31", "acc * 9223372036854775807"),
            ):
                with self.subTest(changed=changed):
                    self.assertEqual(run(changed, 4)["status"], "incomplete")


if __name__ == "__main__":
    unittest.main()
