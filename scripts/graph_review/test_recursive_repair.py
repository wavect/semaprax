"""Exercise recursive repair reports against real compiler snapshots."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

if importlib.util.find_spec("z3") is None:
    raise unittest.SkipTest("optional z3-solver required")


@unittest.skipUnless(os.environ.get("SPX"), "set SPX to a trusted compiler")
class RecursiveRepairTests(unittest.TestCase):
    def test_comparison_induction_and_receipts(self):
        command = Path(__file__).with_name("check_recursive_repair.py").resolve()
        fixtures = command.parents[2] / "benchmarks/cross-language-v1/vera/recursion"
        baseline = (fixtures / "good.spx").read_bytes()
        restricted = baseline.replace(
            b"requires x >= 0", b"requires x >= 0\n    requires x <= 10"
        )
        changed_promise = baseline.replace(
            b"ensures result == 0", b"ensures result == 1"
        ).replace(b"if x == 0 { 0 }", b"if x == 0 { 1 }")
        self.assertNotEqual(restricted, baseline)
        self.assertNotEqual(changed_promise, baseline)
        cases = [
            ("unchanged", baseline, "proved", "compatible", "proved"),
            ("restricted", restricted, "refuted", "breaking", "proved"),
            ("changed promise", changed_promise, "refuted", "breaking", "proved"),
            (
                "bad base",
                (fixtures / "bad_base.spx").read_bytes(),
                "refuted",
                "compatible",
                "refuted",
            ),
            (
                "stuck",
                (fixtures / "stuck.spx").read_bytes(),
                "incomplete",
                "compatible",
                "incomplete",
            ),
        ]
        exits = {"proved": 0, "refuted": 3, "incomplete": 4}
        with tempfile.TemporaryDirectory() as work:
            work = Path(work)
            original = work / "baseline.spx"
            source = work / "candidate.spx"
            receipt = work / "receipt.json"
            original.write_bytes(baseline)

            def run(expected, *extra):
                process = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        command,
                        "--baseline",
                        original,
                        "--source",
                        source,
                        "--compiler",
                        os.environ["SPX"],
                        "--scratch",
                        work,
                        *extra,
                    ],
                    capture_output=True,
                    timeout=180,
                )
                self.assertEqual(process.returncode, expected, process.stderr)
                if expected == 2:
                    self.assertEqual(process.stdout, b"")
                    self.assertIn(b"refused", process.stderr.lower())
                return process.stdout

            for name, candidate, status, comparison, induction in cases:
                with self.subTest(case=name):
                    source.write_bytes(candidate)
                    full = run(exits[status])
                    report = json.loads(full)
                    self.assertEqual(report["status"], status)
                    self.assertEqual(report["comparison"]["status"], comparison)
                    self.assertEqual(report["induction"]["status"], induction)
                    receipt.write_bytes(full)
                    compact = run(exits[status], "--verify", receipt, "--compact")
                    compact_doc = json.loads(compact)
                    self.assertEqual(compact_doc["status"], status)
                    self.assertEqual(compact_doc["comparison"]["status"], comparison)
                    self.assertEqual(compact_doc["induction"]["status"], induction)
                    self.assertLess(len(compact), len(full))
                    self.assertEqual(source.read_bytes(), candidate)
                    self.assertEqual(original.read_bytes(), baseline)

            source.write_bytes(baseline)
            full = run(0)
            receipt.write_bytes(full)
            compact = run(0, "--verify", receipt, "--compact")
            run(2, "--compact", "--max-bytes", str(len(compact) - 1))
            source.write_bytes(baseline + b"\n")
            run(2, "--verify", receipt)
            source.write_bytes(baseline)
            for stale in (
                compact,
                full[:-1],
                full + b" ",
                full.replace(b'"proved"', b'"refuted"', 1),
            ):
                receipt.write_bytes(stale)
                run(2, "--verify", receipt)
            self.assertEqual(source.read_bytes(), baseline)
            self.assertEqual(original.read_bytes(), baseline)
