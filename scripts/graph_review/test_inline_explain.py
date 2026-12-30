"""Opt-in explanations for inline scalar contract checks."""

import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from test_inline_unique import SOURCE, TOOLS

HERE = Path(__file__).resolve().parent
WRONG = SOURCE.replace(
    "        ensures (result == x)",
    "        requires (x == 1)\n        ensures (result == x)",
).replace("{ x }", "{ 0 }")


@unittest.skipUnless(
    all(value and Path(value).is_absolute() for value in TOOLS)
    and importlib.util.find_spec("z3"),
    "set absolute SPX, SEMAPRAX_INLINE and SEMAPRAX_INLINE_BUILDER and install Z3",
)
class LiveInlineExplain(unittest.TestCase):
    def test_explanation_and_verified_receipt(self):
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
                        str(HERE / "verify_contracts.py"),
                        "--compiler",
                        compiler,
                        "--scratch",
                        str(root),
                        "--rust-source",
                        str(host),
                        "--inline",
                        inline,
                        "--builder",
                        builder,
                        "--unique-result",
                        "math.identity",
                        *map(str, extra),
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
                if expected == 2:
                    self.assertEqual(process.stdout, b"")
                return process.stdout

            receipt.write_bytes(run(SOURCE, 0))
            explanation = run(SOURCE, 0, "--verify", receipt, "--explain").decode()
            for text in ("SEMAPRAX only", "proved", "unique", "math.identity"):
                self.assertIn(text, explanation)
            run(SOURCE + "// host comment\n", 2, "--verify", receipt, "--explain")
            for options in (("--max-bytes", "8"), ("--compact",), ("--verdict",)):
                with self.subTest(options=options):
                    run(SOURCE, 2, "--explain", *options)

            weak = SOURCE.replace("result == x", "result == x || result == 0")
            report = json.loads(run(weak, 3))
            answers = report["uniqueness"]["witness"]["answers"]
            self.assertEqual(len(answers), 2)
            self.assertNotEqual(*answers)
            explanation = run(weak, 3, "--explain").decode()
            self.assertIn("SEMAPRAX only — refuted", explanation)
            self.assertIn("ambiguous", explanation)
            for answer in answers:
                self.assertIn(answer, explanation)

            explanation = run(WRONG, 3, "--explain").decode()
            for text in ("refuted", "ensures #1", "x=1", "0 == 1"):
                self.assertIn(text, explanation)


if __name__ == "__main__":
    unittest.main()
