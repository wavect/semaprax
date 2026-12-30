"""Opt-in live human-readable contract counterexample explanations."""

import importlib.util
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
SPX = os.getenv("SPX")


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and importlib.util.find_spec("z3"),
    "set absolute SPX and install Z3",
)
class LiveContractExplain(unittest.TestCase):
    def run_source(self, source, code, *extra):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            path = root / "example.spx"
            path.write_text(source)
            cmd = [
                sys.executable,
                "-IB",
                HERE / "verify_contracts.py",
                "--compiler",
                SPX,
                "--scratch",
                root,
                "--source",
                path,
                "--explain",
                *extra,
            ]
            proc = subprocess.run(cmd, cwd=root, capture_output=True, timeout=120)
            self.assertEqual(proc.returncode, code, (proc.stderr, proc.stdout[-2000:]))
            return proc.stdout.decode(), proc.stderr.decode()

    def test_helper_requires_and_direct_ensures(self):
        helper = """module demo;
@id("demo.helper") fn helper(x: i64) -> i64 requires x > 0 ensures result == x { x }
@id("demo.caller") fn caller(value: i64) -> i64 requires value == 0 ensures result == value { helper(value) }
@id("demo.main") fn main() -> i64 ensures result == 0 { 0 }
"""
        text, _ = self.run_source(helper, 3)
        for expected in ("demo.helper", "requires #1", "0 > 0", "value=0", "refuted"):
            self.assertIn(expected, text)
        direct = """module demo;
@id("demo.bad") fn bad(x: i64) -> i64 requires x == 0 ensures x == 1 { x }
@id("demo.main") fn main() -> i64 ensures result == 0 { 0 }
"""
        text, _ = self.run_source(direct, 3)
        for expected in ("ensures #1", "0 == 1", "refuted"):
            self.assertIn(expected, text)

    def test_comparison_operand_traps(self):
        source = """module demo;
@id("demo.bad") fn bad(x: i64) -> i64 requires x == 0 ensures result == 1 / x { x }
@id("demo.main") fn main() -> i64 ensures result == 0 { 0 }
"""
        text, _ = self.run_source(source, 3)
        self.assertIn("ensures #1", text)
        self.assertIn("semaprax.arithmetic.v1", text)
        self.assertNotIn(" == ", text)

    def test_incomplete_and_lazy(self):
        for clause in ("", "requires x > 0 requires x < 0 ensures result == x"):
            source = f"""module demo;
@id("demo.f") fn f(x: i64) -> i64 {clause} {{ x }}
@id("demo.main") fn main() -> i64 ensures result == 0 {{ 0 }}
"""
            text, _ = self.run_source(source, 4)
            self.assertIn("incomplete", text)
        lazy = """module demo;
@id("demo.lazy") fn lazy(x: i64) -> bool ensures result == true { true || 1 / (x - x) > 0 }
@id("demo.main") fn main() -> i64 ensures result == 0 { 0 }
"""
        text, _ = self.run_source(lazy, 0)
        self.assertIn("proved", text)

    def test_batch_is_refused(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            files = [root / "a.spx", root / "b.spx"]
            for path in files:
                path.write_text(
                    'module demo; @id("demo.main") fn main() -> i64 { 0 }\n'
                )
            proc = subprocess.run(
                [
                    sys.executable,
                    "-IB",
                    HERE / "verify_contracts.py",
                    "--compiler",
                    SPX,
                    "--scratch",
                    root,
                    "--batch",
                    *files,
                    "--explain",
                ],
                cwd=root,
                capture_output=True,
                timeout=120,
            )
            self.assertEqual(proc.returncode, 2)
            self.assertEqual(proc.stdout, b"")
            self.assertTrue(proc.stderr)


if __name__ == "__main__":
    unittest.main()
