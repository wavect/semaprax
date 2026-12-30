"""Opt-in live whole-module verification of checked affine folds."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
FIXTURE = HERE.parents[1] / "benchmarks/bend2-law-v1/fixtures/parallel-fold-v1/plain.spx"


@unittest.skipUnless(os.environ.get("SPX"), "set SPX to a trusted compiler")
class LiveFoldContracts(unittest.TestCase):
    def test_affine_calls_proof_receipt_and_refusals(self):
        source = FIXTURE.read_text().replace(
            "fn fold(seed: i64) -> i64 {",
            "fn fold(seed: i64) -> i64\n"
            "    requires seed >= 0 && seed < 4294967296\n"
            "    ensures result >= 0 && result < 4294967296\n{",
        ).replace(
            "fn main() -> i64 {", "fn main() -> i64 ensures result == 2552465940 {"
        )
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            path = root / "input.spx"

            def run(text, code, *extra):
                path.write_text(text)
                proc = subprocess.run(
                    [sys.executable, "-I", "-B", HERE / "verify_contracts.py",
                     "--compiler", os.environ["SPX"], "--scratch", root,
                     "--source", path, *extra],
                    capture_output=True, timeout=120,
                )
                self.assertEqual(proc.returncode, code, (proc.stderr, proc.stdout[-900:]))
                if code == 2:
                    self.assertEqual(proc.stdout, b"")
                    self.assertTrue(proc.stderr)
                    return None
                self.assertEqual(proc.stderr, b"")
                return proc.stdout

            raw = run(source, 0)
            report = json.loads(raw)
            self.assertEqual(report["engine"], "affine_calls")
            self.assertEqual(report["status"], "proved")
            self.assertEqual(report["authority"], "none")
            self.assertFalse(report["runtime_limits_proved"])
            self.assertTrue(all(row["status"] == "proved" for row in report["functions"]))
            receipt = root / "receipt.json"
            receipt.write_bytes(raw)
            self.assertEqual(run(source, 0, "--verify", receipt), raw)
            run(source + "\n", 2, "--verify", receipt)

            small = source.replace("count = 12000000", "count = 2").replace(
                "result == 2552465940", "result == 19344"
            )
            false = small.replace("result >= 0 && result < 4294967296", "result < 0")
            failed = json.loads(run(false, 3))
            fold = next(row for row in failed["functions"] if row["id"] == "folds.fold")
            self.assertEqual(fold["replay"]["mode"], "interpreter_trace")
            self.assertEqual(fold["replay"]["failure"]["phase"], "ensures")
            self.assertEqual(fold["replay"]["status"]["code"], 2)

            for changed in (
                source.replace("seed < 4294967296", "seed < 0"),
                source.replace("acc * 31", "acc * 9223372036854775807"),
                source.replace("count = count - 1", "count = count - 2"),
            ):
                with self.subTest(changed=changed):
                    self.assertNotEqual(changed, source)
                    report = json.loads(run(changed, 4))
                    self.assertEqual(report["status"], "incomplete")


if __name__ == "__main__":
    unittest.main()
