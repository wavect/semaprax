"""Opt-in live mixed scalar/record contract calls and replay."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
COMPILER = os.environ.get("SPX")
SOURCE = (HERE / "../../benchmarks/cross-language-v1/ailang/shipping.spx").read_text()


@unittest.skipUnless(
    COMPILER and Path(COMPILER).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and Z3 required",
)
class LiveRecordCalls(unittest.TestCase):
    def test_mixed_calls_replay_and_refusals(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            path, receipt = root / "input.spx", root / "full.json"

            def run(source, codes, *extra):
                path.write_text(source)
                proc = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        str(HERE / "verify_contracts.py"),
                        "--record-contracts",
                        "--source",
                        str(path),
                        "--compiler",
                        COMPILER,
                        "--scratch",
                        str(root),
                        *map(str, extra),
                    ],
                    capture_output=True,
                    timeout=120,
                )
                self.assertIn(proc.returncode, codes, (proc.stderr, proc.stdout[-900:]))
                if proc.returncode == 2:
                    self.assertEqual(proc.stdout, b"")
                    return proc.stdout, None
                return proc.stdout, json.loads(proc.stdout)

            _, report = run(SOURCE, (3,))
            rows = {row["id"]: row for row in report["functions"]}
            self.assertEqual(rows["shipping.step"]["status"], "proved")
            for id, stack in (
                ("shipping.total", ["shipping.total", "shipping.step"]),
                ("shipping.plan", ["shipping.plan", "shipping.total", "shipping.step"]),
            ):
                self.assertEqual(rows[id]["status"], "refuted")
                replay = rows[id]["witness"]["replay"]
                self.assertEqual(replay["function"], "shipping.step")
                self.assertEqual(replay["phase"], "requires")
                self.assertEqual(replay["status"]["code"], 1)
                self.assertEqual(replay["stack"], stack)

            fixed = SOURCE.replace(
                "if r.enabled { step(r.n) }", "if r.enabled && r.n >= 0 { step(r.n) }"
            )
            raw, report = run(fixed, (0,))
            self.assertEqual(report["status"], "proved")
            self.assertTrue(
                all(row["status"] == "proved" for row in report["functions"])
            )
            receipt.write_bytes(raw)
            self.assertEqual(run(fixed, (0,), "--verify", receipt)[0], raw)
            run(fixed + "\n", (2,), "--verify", receipt)

            recursive = fixed.replace(
                "{ n }", "{ if n == 0 { 0 } else { step(n - 1) } }", 1
            )
            _, result = run(recursive, (2, 4))
            if result is not None:
                self.assertEqual(result["status"], "incomplete")
            wrong = fixed.replace("{ n }", "{ if n == 1 { -1 } else { n } }", 1)
            _, report = run(wrong, (3,))
            rows = {row["id"]: row for row in report["functions"]}
            replay = rows["shipping.plan"]["witness"]["replay"]
            self.assertEqual(replay["function"], "shipping.step")
            self.assertEqual(replay["phase"], "ensures")
            self.assertEqual(replay["status"]["code"], 2)
            self.assertEqual(
                replay["stack"], ["shipping.plan", "shipping.total", "shipping.step"]
            )
            overflow = fixed.replace("{ n }", "{ n + 1 }", 1)
            _, report = run(overflow, (3,))
            rows = {row["id"]: row for row in report["functions"]}
            replay = rows["shipping.plan"]["witness"]["replay"]
            self.assertEqual(replay["function"], "shipping.step")
            self.assertEqual(replay["status"]["domain_id"], "semaprax.arithmetic.v1")
            self.assertEqual(
                replay["stack"], ["shipping.plan", "shipping.total", "shipping.step"]
            )


if __name__ == "__main__":
    unittest.main()
