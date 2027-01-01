"""Opt-in Unicode tuple proofs, witness replay, and independent receipt checks."""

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
SOURCE = r"""module glyphs;
@id("glyphs.swap") fn swap(t:(char,char))->(char,char)
    ensures result.0 == t.1
    ensures result.1 == t.0
{ let (a, b) = t; (b, a) }
@id("glyphs.astral") fn astral(t:(char,i64))->(char,i64)
    requires t.0 == '\u{1f600}'
    ensures result.0 == t.0
    ensures result.1 == t.1
{ let (a, b) = t; (a, b) }
@id("glyphs.ordered") fn ordered(t:(char,char))->(char,bool)
    ensures result.0 == t.0
    ensures result.1 == (t.0 < t.1)
{ let (a, b) = t; (a, a < b) }
@id("glyphs.main") fn main()->i64 { 0 }
"""
FLOAT = r"""module floats;
@id("floats.pair") fn pair(t:(f64,bool))->(f64,bool)
    ensures result.1 == t.1
{ let (a, b) = t; (a, b) }
@id("floats.main") fn main()->i64 { 0 }
"""


@unittest.skipUnless(importlib.util.find_spec("z3"), "local z3-solver required")
class CharWire(unittest.TestCase):
    def test_unicode_boundaries_and_hostile_literals(self):
        for code in (0, 0xD7FF, 0xE000, 0x1F600, 0x10FFFF):
            value = records.char_literal(code)
            self.assertEqual(records.char_value(value), code)
            self.assertEqual(exercise_tuple._scalar("char", value), value)
            self.assertEqual(audit.char_value(value), code)
        for bad in (
            "'\\u{d800}'",
            "'\\u{dfff}'",
            "'\\u{110000}'",
            "'\\u{0001}'",
            "'a'",
            "'\\u{1F600}'",
        ):
            for parse in (
                records.char_value,
                lambda text: exercise_tuple._scalar("char", text),
                audit.char_value,
            ):
                with self.assertRaises(ValueError):
                    parse(bad)


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and local z3-solver required",
)
class CharProofs(unittest.TestCase):
    def test_char_tuple_proof_exercise_and_replay(self):
        with tempfile.TemporaryDirectory(
            prefix="tuple-char-", dir=os.environ.get("TMPDIR")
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

            raw, good = run(
                SOURCE, 0, "--exercise", "--exercise-limit", "5", "--strict-coverage"
            )
            self.assertEqual(good["status"], "proved")
            self.assertEqual(good["exercise"]["status"], "passed")
            cases = [
                case for row in good["exercise"]["functions"] for case in row["cases"]
            ]
            self.assertTrue(any("\\u{1f600}" in str(case) for case in cases))
            self.assertTrue(all(case["exact_tuple_match"] for case in cases))
            receipt.write_bytes(raw)
            self.assertEqual(
                run(
                    SOURCE,
                    0,
                    "--exercise",
                    "--exercise-limit",
                    "5",
                    "--strict-coverage",
                    "--replay",
                    receipt,
                )[0],
                raw,
            )
            wrong = SOURCE.replace(
                "{ let (a, b) = t; (b, a) }", "{ let (a, b) = t; (a, b) }"
            )
            self.assertNotEqual(wrong, SOURCE)
            _, bad = run(wrong, 3)
            row = next(
                row
                for row in bad["analysis"]["functions"]
                if row["id"] == "glyphs.swap"
            )
            self.assertEqual(row["status"], "refuted")
            self.assertEqual(row["witness"]["replay"]["mode"], "interpreter_trace")
            _, incomplete = run(FLOAT, 4)
            self.assertEqual(incomplete["status"], "incomplete")
