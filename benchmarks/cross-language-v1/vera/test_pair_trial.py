"""Live Vera/SEMAPRAX pair comparison and exact replay."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SPX = os.environ.get("SPX")
READY = (
    importlib.util.find_spec("vera") is not None
    and importlib.util.find_spec("z3") is not None
)
CLI = Path(__file__).with_name("pair_trial.py").resolve()


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and READY, "requires trusted SPX, Vera and z3"
)
class PairTrialLive(unittest.TestCase):
    def test_comparison_and_exact_replay(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            cmd = [
                sys.executable,
                "-I",
                "-B",
                str(CLI),
                "--compiler",
                SPX,
                "--scratch",
                str(root),
            ]
            first = subprocess.run(cmd, capture_output=True, timeout=300)
            self.assertEqual(first.returncode, 0, first.stderr)
            report = json.loads(first.stdout)
            for name, unreachable in [("independent", 0), ("correlated", 2)]:
                case = report["cases"][name]
                self.assertEqual(case["semaprax"]["counts"]["targets"], 9)
                self.assertEqual(case["semaprax"]["counts"]["unreachable"], unreachable)
                self.assertGreater(case["vera"]["reported_trials"], 0)
                self.assertEqual(
                    case["vera"]["reported_trials"], len(case["vera"]["executions"])
                )
            receipt = root / "receipt.json"
            receipt.write_bytes(first.stdout)
            replay = subprocess.run(
                cmd + ["--verify", str(receipt)], capture_output=True, timeout=300
            )
            self.assertEqual(replay.returncode, 0, replay.stderr)
            self.assertEqual(replay.stdout, first.stdout)
            receipt.write_bytes(first.stdout + b" ")
            stale = subprocess.run(
                cmd + ["--verify", str(receipt)], capture_output=True, timeout=300
            )
            self.assertNotEqual(stale.returncode, 0)
            self.assertEqual(stale.stdout, b"")
