"""Opt-in backend audit of concretely exercised contract cases."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import backends  # noqa: E402
import exercise_backends  # noqa: E402

SPX = os.environ.get("SPX", "")
CLANG = os.environ.get("CLANG", "")
NODE = os.environ.get("NODE", "")
PY = os.environ.get("PY", "")
TMPDIR = os.environ.get("TMPDIR", "")
SOURCE = """module exercise;
@id("exercise.narrow") fn narrow(x:i64)->i64
    requires x == 123456789
    ensures result == x
{ x }
@id("exercise.flag") fn flag(x:bool)->bool ensures result == x { x }
@id("exercise.main") fn main()->i64 ensures result == 42 { 42 }
"""


class Decision(unittest.TestCase):
    def test_equal_lanes_must_also_equal_expected(self):
        lanes = {
            name: {"status": "observed", "outcome": backends.scalar("7")}
            for name in backends.LANES
        }
        self.assertEqual(exercise_backends.decision(lanes, "7"), "agreed_return")
        self.assertEqual(exercise_backends.decision(lanes, "8"), "disagreement")
        lanes["wasm"] = dict(status="timeout")
        self.assertEqual(exercise_backends.decision(lanes, "7"), "incomplete")
        lanes["native"]["outcome"] = backends.scalar("6")
        self.assertEqual(exercise_backends.decision(lanes, "7"), "disagreement")

    def test_incomplete_execution_preserves_artifact(self):
        for result, status in [
            ((0, b'{"status":"trap"}\n', b""), "trap"),
            ((2, b"", b"error"), "process_failure"),
            ((0, b"x", b""), "malformed"),
            (ValueError("compiler timeout"), "timeout"),
        ]:
            with self.subTest(status=status), tempfile.TemporaryDirectory() as work:
                root = Path(work).resolve()
                (root / "pkg").mkdir()
                (root / "pkg/app.wasm").write_bytes(b"fixture")
                tool = Path(sys.executable)
                with patch.object(
                    backends.check, "run_command", side_effect=[(0, b"", b""), result]
                ):
                    record = backends.execute_sample("wasm", tool, tool, root)
                self.assertEqual(
                    record,
                    dict(status=status, artifact=backends.review.digest(b"fixture")),
                )


@unittest.skipUnless(
    all(p and Path(p).is_absolute() for p in (SPX, CLANG, NODE, PY, TMPDIR)),
    "absolute SPX, CLANG, NODE, PY with z3, and TMPDIR required",
)
class LiveExerciseBackends(unittest.TestCase):
    def test_exercised_cases_are_bound_to_receipt_and_source(self):
        with tempfile.TemporaryDirectory(
            prefix="exercise-backends-", dir=TMPDIR
        ) as work:
            root = Path(work).resolve()
            source, receipt = root / "input.spx", root / "receipt.json"
            source.write_text(SOURCE)
            proof = subprocess.run(
                [
                    SPX,
                    "verify",
                    "--contracts",
                    str(source),
                    "--exercise",
                    "--full",
                    "--solver",
                    PY,
                    "--scratch",
                    str(root),
                ],
                cwd=root,
                capture_output=True,
                timeout=120,
            )
            self.assertEqual(proof.returncode, 0, (proof.stdout, proof.stderr))
            receipt.write_bytes(proof.stdout)

            def audit(function, case, *extra, execute=True):
                args = [
                    sys.executable,
                    "-IB",
                    str(HERE / "exercise_backends.py"),
                    "--compiler",
                    SPX,
                    "--source",
                    str(source),
                    "--scratch",
                    str(root),
                    "--clang",
                    CLANG,
                    "--node",
                    NODE,
                    "--solver",
                    PY,
                    "--receipt",
                    str(receipt),
                    "--function",
                    function,
                    "--case",
                    str(case),
                    *extra,
                ]
                if execute:
                    args.append("--execute")
                return subprocess.run(args, cwd=root, capture_output=True, timeout=120)

            for function, index, expected in [
                ("exercise.narrow", 0, "123456789"),
                ("exercise.flag", 1, "true"),
            ]:
                out = audit(function, index)
                self.assertEqual(out.returncode, 0, (out.stdout, out.stderr))
                result = json.loads(out.stdout)
                self.assertEqual(result["status"], "agreed_return")
                self.assertEqual(result["expected"], expected)
                self.assertEqual(
                    set(result["lanes"]), {"interpreter", "native", "wasm"}
                )
                for name, lane in result["lanes"].items():
                    self.assertEqual(lane["status"], "observed")
                    if name != "interpreter":
                        self.assertTrue(lane["artifact"].startswith("sha256:"))

            report = json.loads(proof.stdout)
            row = next(
                r
                for r in report["exercise"]["functions"]
                if r["id"] == "exercise.narrow"
            )
            make = exercise_backends.body_replay.caller

            def edited(data, node, args):
                return make(data, node, ["123456788"])

            with patch.object(exercise_backends.body_replay, "caller", edited):
                with self.assertRaisesRegex(ValueError, "wrong integer"):
                    exercise_backends.wrapper(
                        Path(SPX), source.read_bytes(), report, row, row["cases"][0]
                    )

            denied = audit("exercise.narrow", 1)
            self.assertEqual((denied.returncode, denied.stdout), (2, b""))
            self.assertIn(b"unexercised case", denied.stderr)
            denied = audit("exercise.narrow", 0, execute=False)
            self.assertEqual((denied.returncode, denied.stdout), (2, b""))
            original = receipt.read_bytes()
            receipt.write_bytes(original + b" ")
            denied = audit("exercise.narrow", 0)
            self.assertEqual((denied.returncode, denied.stdout), (2, b""))
            receipt.write_bytes(original)
            source.write_text(SOURCE + "\n")
            denied = audit("exercise.narrow", 0)
            self.assertEqual((denied.returncode, denied.stdout), (2, b""))


if __name__ == "__main__":
    unittest.main()
