"""Opt-in live uniqueness checks for inline Rust contract receipts."""

import hashlib
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
TOOLS = [
    os.environ.get(name)
    for name in ("SPX", "SEMAPRAX_INLINE", "SEMAPRAX_INLINE_BUILDER")
]
SOURCE = """use math_bridge::semaprax;
semaprax! {
    mod math;
    fn identity(x: i64) -> i64
        ensures (result == x)
    { x }
}
fn main() {}
"""


@unittest.skipUnless(
    all(value and Path(value).is_absolute() for value in TOOLS)
    and importlib.util.find_spec("z3"),
    "set absolute SPX, SEMAPRAX_INLINE and SEMAPRAX_INLINE_BUILDER and install Z3",
)
class LiveInlineUnique(unittest.TestCase):
    def test_inline_unique_ambiguous_and_receipt(self):
        compiler, inline, builder = TOOLS
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            host, receipt = root / "host.rs", root / "receipt.json"

            def run(source, expected, *extra):
                host.write_text(source)
                process = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        HERE / "verify_contracts.py",
                        "--compiler",
                        compiler,
                        "--scratch",
                        root,
                        "--rust-source",
                        host,
                        "--inline",
                        inline,
                        "--builder",
                        builder,
                        "--unique-result",
                        "math.identity",
                        *extra,
                    ],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(
                    process.returncode,
                    expected,
                    (process.stderr, process.stdout[-900:]),
                )
                self.assertEqual(host.read_text(), source)
                if expected == 2:
                    self.assertEqual(process.stdout, b"")
                    self.assertTrue(process.stderr)
                else:
                    self.assertEqual(process.stderr, b"")
                return process.stdout

            raw = run(SOURCE, 0)
            report = json.loads(raw)
            self.assertEqual(report["status"], "proved")
            self.assertEqual(report["scope"], "inline_semaprax_only")
            self.assertEqual(
                report["uniqueness"],
                {"id": "math.identity", "status": "unique", "witness": None},
            )
            receipt.write_bytes(raw)
            verdict_raw = run(
                SOURCE, 0, "--verify", receipt, "--verdict", "--max-bytes", "512"
            )
            self.assertLessEqual(len(verdict_raw), 512)
            verdict = json.loads(verdict_raw)
            self.assertEqual(verdict["scope"], "inline_semaprax_only")
            self.assertEqual(
                verdict["full"], "sha256:" + hashlib.sha256(raw).hexdigest()
            )
            self.assertEqual(
                verdict["items"][0]["uniqueness"],
                {"id": "math.identity", "status": "unique"},
            )
            run(SOURCE + "// host comment\n", 2, "--verify", receipt)

            weak = SOURCE.replace("result == x", "result == x || result == 0")
            self.assertNotEqual(weak, SOURCE)
            ambiguous = json.loads(run(weak, 3))
            self.assertEqual(ambiguous["scope"], "inline_semaprax_only")
            self.assertEqual(ambiguous["status"], "refuted")
            decision = ambiguous["uniqueness"]
            self.assertEqual(
                (decision["id"], decision["status"]), ("math.identity", "ambiguous")
            )
            answers = decision["witness"]["answers"]
            self.assertEqual(len(answers), 2)
            self.assertTrue(all(isinstance(answer, str) for answer in answers))
            self.assertNotEqual(answers[0], answers[1])


if __name__ == "__main__":
    unittest.main()
