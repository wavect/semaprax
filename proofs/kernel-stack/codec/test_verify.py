"""Exercise the single-input CLI without reusing a benchmark certificate."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import verify as v  # noqa: E402


class CheckedFile(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory(dir=os.environ["SCRATCH"])
        self.addCleanup(scratch.cleanup)
        self.work = Path(scratch.name)
        self.source = HERE / "difference.spx"
        self.compiler = os.environ["SPX"]
        self.command = [
            sys.executable,
            "-I",
            "-B",
            HERE / "verify.py",
            "--compiler",
            self.compiler,
            "--node",
            os.environ["NODE"],
            "--lean",
            os.environ["LEAN"],
            "--scratch",
            self.work,
        ]

    def submit(self, source, *extra, failure=None):
        p = subprocess.run(
            [*self.command, "--source", source, *extra],
            capture_output=True,
            timeout=480,
        )
        if failure is not None:
            self.assertNotEqual(p.returncode, 0)
            self.assertEqual(p.stdout, b"")
            self.assertIn(failure, p.stderr)
        else:
            self.assertEqual(p.returncode, 0, p.stderr[-500:])
            self.assertEqual(p.stderr, b"")
            return p.stdout

    def test_receipt_replay_and_identical_binary(self):
        source = self.work / "case.spx"
        source.write_bytes(self.source.read_bytes())
        v.r.run(
            self.work,
            self.compiler,
            "build",
            source.name,
            "--target",
            "wasm",
            "-o",
            "web",
        )
        binary = self.work / "web/app.wasm"
        receipt = self.work / "verified.json"
        receipt.write_bytes(self.submit(source))
        data = json.loads(receipt.read_bytes())
        self.assertEqual(data["case"]["outcome"], {"value": "128"})
        self.assertEqual(data["case"]["module"], v.r.sha(binary.read_bytes()))
        for name in ("written", "constructed", "certified"):
            self.assertIn("StackCase0." + name, data["lean"]["axioms"])
        checked = self.submit(
            source, "--artifact", binary, "--emit-wasm", "--verify", receipt
        )
        self.assertEqual(checked, binary.read_bytes())
        receipt.write_bytes(receipt.read_bytes() + b" ")
        self.submit(
            source, "--emit-wasm", "--verify", receipt, failure=b"stale receipt"
        )
        binary.write_bytes(checked[:-1] + b"\x00")
        self.submit(
            source, "--artifact", binary, "--emit-wasm", failure=b"artifact differs"
        )

    def test_refuse_recursion(self):
        self.submit(
            HERE.parent / "cases/countdown.spx", "--emit-wasm", failure=b"call rank"
        )

    def test_fresh_arithmetic_exception(self):
        source = self.work / "fault.spx"
        source.write_bytes(
            self.source.read_bytes()
            .replace(b"a - b", b"a / b")
            .replace(b"65, 130", b"65, 0")
        )
        report = json.loads(self.submit(source))
        self.assertEqual(report["case"]["outcome"]["status"]["code"], 4)
        self.assertIn("StackCase0.constructed", report["lean"]["axioms"])


if __name__ == "__main__":
    unittest.main()
