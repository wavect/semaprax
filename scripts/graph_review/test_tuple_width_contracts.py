"""Opt-in bounded integer tuple proof and independent witness controls."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "verification_audit"))
if importlib.util.find_spec("z3"):
    import record_contracts as records
    import exercise_tuple
    import exercise_tuple_check as audit
SPX = os.environ.get("SPX", "")
SOLVER = str(Path(sys.executable).absolute())
SOURCE = """module widths;
@id("widths.step") fn step(t:(i32,u8))->(i32,u8)
    requires t.0 < 2147483647i32 && t.1 < 255u8
    ensures result.0 == t.0 + 1i32
    ensures result.1 == t.1 + 1u8
{ let (x, y) = t; (x + 1i32, y + 1u8) }
@id("widths.same") fn same(t:(i32,i32))->(i32,i32)
    ensures result.0 == t.0
    ensures result.1 == t.1
{ let (a, b) = t; (a, b) }
@id("widths.main") fn main()->i64 { 0 }
"""


@unittest.skipUnless(importlib.util.find_spec("z3"), "local z3-solver required")
class WidthWire(unittest.TestCase):
    def test_integer_width_witness_bounds_and_canonical_spelling(self):
        for ty, value in (
            ("i32", -(2**31)),
            ("i32", 2**31 - 1),
            ("u8", 0),
            ("u8", 255),
            ("usize", 0),
            ("usize", 2**64 - 1),
        ):
            text = records.width_literal(ty, value)
            self.assertEqual(exercise_tuple._scalar(ty, text), text)
            self.assertEqual(audit.width_value(ty, text), value)
        for ty, value in (
            ("i32", "-2147483649i32"),
            ("i32", "2147483648i32"),
            ("u8", "-1u8"),
            ("u8", "256u8"),
            ("u8", "01u8"),
            ("usize", "-1usize"),
            ("usize", "18446744073709551616usize"),
            ("usize", "01usize"),
        ):
            for parse in (
                lambda s: exercise_tuple._scalar(ty, s),
                lambda s: audit.width_value(ty, s),
            ):
                with self.assertRaises(ValueError):
                    parse(value)


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and local z3-solver required",
)
class WidthProof(unittest.TestCase):
    def test_width_tuple_proof_exercise_replay_and_overflow(self):
        with tempfile.TemporaryDirectory(
            prefix="tuple-width-", dir=os.environ.get("TMPDIR")
        ) as work:
            root = Path(work).resolve()
            source, receipt = root / "input.spx", root / "proof.json"

            def run(text, code, *extra):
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
                        "--full",
                        *map(str, extra),
                    ],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(
                    result.returncode, code, (result.stdout[-1500:], result.stderr)
                )
                return result.stdout, json.loads(result.stdout)

            args = ("--exercise", "--exercise-limit", "5", "--strict-coverage")
            raw, good = run(SOURCE, 0, *args)
            self.assertEqual(good["status"], "proved")
            self.assertEqual(good["exercise"]["status"], "passed")
            self.assertTrue(
                all(
                    case["exact_tuple_match"]
                    for row in good["exercise"]["functions"]
                    for case in row["cases"]
                )
            )
            receipt.write_bytes(raw)
            self.assertEqual(run(SOURCE, 0, *args, "--replay", receipt)[0], raw)
            wrong = SOURCE.replace(
                "{ let (a, b) = t; (a, b) }", "{ let (a, b) = t; (b, a) }"
            )
            _, bad = run(wrong, 3)
            row = next(
                row
                for row in bad["analysis"]["functions"]
                if row["id"] == "widths.same"
            )
            self.assertEqual(row["status"], "refuted")
            self.assertEqual(row["witness"]["replay"]["mode"], "interpreter_trace")
            overflow = SOURCE.replace("t.0 < 2147483647i32", "t.0 == 2147483647i32")
            _, bad = run(overflow, 3)
            row = next(
                row
                for row in bad["analysis"]["functions"]
                if row["id"] == "widths.step"
            )
            self.assertEqual(
                row["witness"]["replay"]["status"]["domain_id"],
                "semaprax.arithmetic.v1",
            )
            self.assertEqual(row["witness"]["replay"]["status"]["code"], 1)


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and local z3-solver required",
)
class UsizeTupleProof(unittest.TestCase):
    def test_usize_tuple_boundary_receipt_and_wrong_order(self):
        source_text = """module usizes;
@id(\"usizes.swap\") fn swap(t:(usize,usize))->(usize,usize)
    requires t.0 == 18446744073709551615usize && t.1 == 0usize
    ensures result.0 == t.0 ensures result.1 == t.1
{ let (a, b) = t; (a, b) }
@id(\"usizes.main\") fn main()->i64 { 0 }
"""
        with tempfile.TemporaryDirectory(
            prefix="tuple-usize-", dir=os.environ.get("TMPDIR")
        ) as work:
            root = Path(work).resolve()
            source, receipt = root / "input.spx", root / "proof.json"

            def run(text, code, *extra):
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
                        "--full",
                        *map(str, extra),
                    ],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(
                    result.returncode, code, (result.stdout[-1500:], result.stderr)
                )
                return result.stdout, json.loads(result.stdout)

            args = ("--exercise", "--exercise-limit", "5", "--strict-coverage")
            raw, good = run(source_text, 0, *args)
            self.assertEqual(good["exercise"]["status"], "passed")
            receipt.write_bytes(raw)
            self.assertEqual(run(source_text, 0, *args, "--replay", receipt)[0], raw)
            wrong = source_text.replace("(a, b) }", "(b, a) }")
            _, bad = run(wrong, 3)
            row = next(
                row
                for row in bad["analysis"]["functions"]
                if row["id"] == "usizes.swap"
            )
            self.assertEqual(row["witness"]["replay"]["mode"], "interpreter_trace")
