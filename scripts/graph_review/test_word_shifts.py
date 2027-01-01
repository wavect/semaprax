"""Opt-in real-compiler proof parity for signed word operations."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
RECURSIVE = """module words;
@id("words.down")
fn down(n: i64, x: i64) -> i64
    requires n >= 0 && x >= 0
    ensures result == i64_ushr(i64_bit_not(i64_bit_not(x)), 1)
{
    if n == 0 { i64_ushr(i64_bit_not(i64_bit_not(x)), 1) } else { down(n - 1, x) }
}
@id("app.main")
fn main() -> i64 ensures result == 21 { down(3, 42) }
"""
FALSE_SHIFT = """module words;
@id("words.shift")
fn shift() -> i64 ensures result == i64_ushr(-1, 1) { i64_shr(i64_bit_not(0), 1) }
@id("app.main")
fn main() -> i64 ensures result == 0 { 0 }
"""
INVALID_SHIFT = """module words;
@id("words.shift")
fn shift() -> i64 ensures result == 0 { i64_shl(1, 64) }
@id("app.main")
fn main() -> i64 ensures result == 0 { 0 }
"""


@unittest.skipUnless(
    os.environ.get("SPX") and importlib.util.find_spec("z3"), "SPX and Z3 required"
)
class LiveWordShifts(unittest.TestCase):
    def test_word_shift_recursive_and_acyclic_command_parity(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            source = root / "words.spx"

            def run(command, text, code):
                source.write_text(text)
                proc = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        HERE / command,
                        "--compiler",
                        os.environ["SPX"],
                        "--scratch",
                        root,
                        "--source",
                        source,
                    ],
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(
                    proc.returncode, code, (proc.stderr, proc.stdout[-900:])
                )
                self.assertEqual(proc.stderr, b"")
                return json.loads(proc.stdout)

            packed = run("verify_contracts.py", (HERE / "packed-byte.spx").read_text(), 0)
            self.assertEqual(packed["status"], "proved")
            self.assertEqual(
                {r["id"]: r["dependencies"] for r in packed["functions"]},
                {
                    "packed.replace": [],
                    "packed.check": ["packed.replace"],
                    "packed.main": ["packed.check"],
                },
            )
            induction = run("prove_induction.py", RECURSIVE, 0)
            module = run("verify_contracts.py", RECURSIVE, 0)
            self.assertEqual(module["engine"], "induction")
            self.assertEqual(induction["functions"], module["functions"])
            down = next(
                row for row in induction["functions"] if row["id"] == "words.down"
            )
            self.assertTrue(
                any(
                    o["phase"] == "decrease" and o["status"] == "proved"
                    for o in down["obligations"]
                )
            )

            for text, domain, code in (
                (FALSE_SHIFT, "semaprax.contract.v1", 2),
                (INVALID_SHIFT, "semaprax.convert.v1", 1),
            ):
                with self.subTest(domain=domain):
                    standalone = run("prove_calls.py", text, 3)
                    module = run("verify_contracts.py", text, 3)
                    self.assertEqual(module["engine"], "calls")
                    row = next(
                        r for r in standalone["functions"] if r["id"] == "words.shift"
                    )
                    other = next(
                        r for r in module["functions"] if r["id"] == "words.shift"
                    )
                    self.assertEqual(row["obligations"], other["obligations"])
                    failed = next(
                        o for o in row["obligations"] if o["status"] == "refuted"
                    )
                    self.assertEqual(failed["replay"]["mode"], "interpreter_trace")
                    self.assertEqual(failed["replay"]["status"]["domain_id"], domain)
                    self.assertEqual(failed["replay"]["status"]["code"], code)


if __name__ == "__main__":
    unittest.main()
