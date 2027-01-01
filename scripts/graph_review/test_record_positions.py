"""Opt-in positional UTF-8 record proofs and concrete fault replay."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SPX = os.environ.get("SPX", "")
SOLVER = str(Path(sys.executable).absolute())
SOURCE = """module positions;
@id("positions.doc") record Doc { @id("positions.text") text: string, }
@id("positions.check") fn check(d: own Doc)->bool
    ensures result == true
{
    match own d { Doc { text } => BODY, }
}
@id("app.main") fn main()->i64 { 0 }
"""


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and local z3-solver required",
)
class RecordPositions(unittest.TestCase):
    def test_positions_proof_fault_order_and_replay(self):
        with tempfile.TemporaryDirectory(prefix="record-positions-") as work:
            root = Path(work).resolve()
            source, receipt = root / "input.spx", root / "full.json"

            def run(body, code, *extra):
                source.write_text(SOURCE.replace("BODY", body), encoding="utf-8")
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
                    result.returncode, code, (result.stdout[-1000:], result.stderr)
                )
                return result.stdout, json.loads(result.stdout)

            # Find is byte-based and must select the first overlapping match.
            good = """if text == "ababa" {
                string_find(text, "aba", 0) == 0 && string_find(text, "aba", 1) == 2
            } else if string_starts_with(text, "é:") {
                string_find(text, ":", 0) == 2 &&
                string_slice(text, 0, 2) == "é" &&
                str_char_at(string_as_str(text), 0usize) == 'é'
            } else { true }"""
            raw, report = run(good, 0)
            self.assertEqual(report["status"], "proved")
            receipt.write_bytes(raw)
            again, _ = run(good, 0, "--replay", receipt)
            self.assertEqual(again, raw)

            # Feed the verified offset to the slice itself, retaining the
            # guard for a missing delimiter.
            run(
                """if string_starts_with(text, "é:") {
                let at = string_find(text, ":", 0);
                if at >= 0 { string_slice(text, 0, at) == "é" } else { false }
            } else { true }""",
                0,
            )
            run(
                'if text == "é" { string_find(text, "x", 0) == -1 && string_find(text, "", 1) == 1 } else { true }',
                0,
            )
            run("string_slice(text, 0, string_len(text)) == text", 0)
            run(
                'if string_starts_with(text, "a") && string_len(text) == 2 { string_find(text, "b", 0) == -1 } else { true }',
                3,
            )

            run(
                """if text == "é:🙂" {
                    let at = string_find(text, ":", 0);
                    if at >= 0 && at + 1 < string_len(text) {
                        str_char_at(string_as_str(text), usize_from_i64(at + 1)) == '🙂'
                    } else { false }
                } else { true }""",
                0,
            )
            # Missing and terminal delimiters never evaluate the conversion.
            for literal in ("", "hello", "end:", "é:", ":"):
                body = f'''if text == "{literal}" {{
                    let at = string_find(text, ":", 0);
                    if at >= 0 && at + 1 < string_len(text) {{
                        str_char_at(string_as_str(text), usize_from_i64(at + 1)) == 'x'
                    }} else {{ true }}
                }} else {{ true }}'''
                run(body, 0)
            # The first of repeated delimiters determines the following scalar.
            for literal, scalar in (("::", ":"), ("a:🙂:", "🙂"), ("a:é", "é")):
                run(
                    f'''if text == "{literal}" {{
                    let at = string_find(text, ":", 0);
                    if at >= 0 && at + 1 < string_len(text) {{
                        str_char_at(string_as_str(text), usize_from_i64(at + 1)) == '{scalar}'
                    }} else {{ false }}
                }} else {{ true }}''',
                    0,
                )
            run(
                """if text == "a:\\u{0}" {
                let at = string_find(text, ":", 0);
                str_char_at(string_as_str(text), usize_from_i64(at + 1)) == '\\u{0}'
            } else { true }""",
                0,
            )
            _, split = run(
                """if text == "é" {
                str_char_at(string_as_str(text), usize_from_i64(1)) == 'x'
            } else { true }""",
                3,
            )
            split_row = next(
                r
                for r in split["analysis"]["functions"]
                if r["id"] == "positions.check"
            )
            self.assertEqual(
                split_row["witness"]["replay"]["status"]["domain_id"],
                "semaprax.convert.v1",
            )
            self.assertEqual(split_row["witness"]["replay"]["status"]["code"], 1)

            # Ordinals count Unicode scalars, not UTF-8 bytes.
            ordinal = """if text == "é🙂\\u{0}" {
                string_scalar_at(string_as_str(text), -1) == -1 &&
                string_scalar_at(string_as_str(text), 0) == 233 &&
                string_scalar_at(string_as_str(text), 1) == 128578 &&
                string_scalar_at(string_as_str(text), 2) == 0 &&
                string_scalar_at(string_as_str(text), 3) == -1
            } else { true }"""
            run(ordinal, 0)
            _, ordinal_failure = run(ordinal.replace("== 128578", "== 128579"), 3)
            row = next(
                r
                for r in ordinal_failure["analysis"]["functions"]
                if r["id"] == "positions.check"
            )
            self.assertEqual(row["witness"]["replay"]["mode"], "interpreter_trace")
            self.assertEqual(
                row["witness"]["replay"]["status"]["domain_id"], "semaprax.contract.v1"
            )
            self.assertEqual(row["witness"]["replay"]["status"]["code"], 2)

            _, negative = run(
                """if text == "" {
                    str_char_at(string_as_str(text), usize_from_i64(-1)) == 'x'
                } else { true }""",
                3,
            )
            fault = next(
                r
                for r in negative["analysis"]["functions"]
                if r["id"] == "positions.check"
            )
            self.assertEqual(
                fault["witness"]["replay"]["status"]["domain_id"], "semaprax.convert.v1"
            )
            self.assertEqual(fault["witness"]["replay"]["status"]["code"], 1)

            cases = [
                (
                    """if text == "é" { str_char_at(string_as_str(text), 1usize) == 'é' } else { true }""",
                    "semaprax.convert.v1",
                    1,
                ),
                (
                    """if text == "é" { string_slice(text, 1, 3) == "" } else { true }""",
                    "semaprax.text.v1",
                    1,
                ),
                ('string_find(text, "needle", -1) == 0', "semaprax.text.v1", 1),
                ('string_slice(text, 1, 0) == ""', "semaprax.text.v1", 1),
                (
                    'if text == "é" { string_slice(text, 0, 1) == "" } else { true }',
                    "semaprax.text.v1",
                    2,
                ),
                (
                    "if text == \"\" { str_char_at(string_as_str(text), 0usize) == 'é' } else { true }",
                    "semaprax.convert.v1",
                    1,
                ),
                # The invalid search is evaluated before the invalid slice.
                (
                    'string_find(text, "needle", -1) == 0 && string_slice(text, 1, 0) == ""',
                    "semaprax.text.v1",
                    1,
                ),
                # A split UTF-8 boundary precedes the invalid character read.
                (
                    'if text == "é" { string_slice(text, 0, 1) == "" && str_char_at(string_as_str(text), 99usize) == \'é\' } else { true }',
                    "semaprax.text.v1",
                    2,
                ),
            ]
            for body, domain, code in cases:
                with self.subTest(body=body):
                    _, failed = run(body, 3)
                    row = next(
                        r
                        for r in failed["analysis"]["functions"]
                        if r["id"] == "positions.check"
                    )
                    self.assertEqual(row["status"], "refuted")
                    replay = row["witness"]["replay"]
                    self.assertEqual(replay["mode"], "interpreter_trace")
                    self.assertEqual(replay["function"], "positions.check")
                    self.assertEqual(replay["status"]["domain_id"], domain)
                    self.assertEqual(replay["status"]["code"], code)
                    self.assertTrue(replay["trace"])


if __name__ == "__main__":
    unittest.main()
