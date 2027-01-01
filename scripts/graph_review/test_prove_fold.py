"""Algebraic fold summaries and opt-in live proof receipts."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from fold_math import prove

HERE = Path(__file__).resolve().parent
FIXTURE = (
    HERE.parents[1] / "benchmarks/bend2-law-v1/fixtures/parallel-fold-v1/plain.spx"
)


class FoldMath(unittest.TestCase):
    def test_fixed_increment_matches_direct_iteration_and_bounds(self):
        for modulus in (2, 5, 17):
            for increment in (0, 1, 17):
                for count in (0, 1, 2, 9):
                    proof = prove(count, 7, modulus, increment)
                    self.assertEqual(proof["increment"], str(increment))
                    for seed in range(modulus):
                        value = seed
                        for _ in range(count):
                            value = (value * 7 + increment) % modulus
                        self.assertEqual(
                            (int(proof["scale"]) * seed + int(proof["offset"]))
                            % modulus,
                            value,
                        )
        self.assertNotIn("increment", prove(2, 7, 17))
        self.assertEqual(
            prove(1, (1 << 63) - 1, 2, 0)["product_max"], str((1 << 63) - 1)
        )
        for args in (
            (1, (1 << 63) - 1, 2, 1),
            (1, (1 << 63) - 1, 3, 0),
            (1, 1, 2, -1),
            (1, 1, 2, True),
        ):
            with self.subTest(args=args), self.assertRaises(ValueError):
                prove(*args)

    def test_summary_matches_small_streams_for_every_seed(self):
        for modulus in (2, 3, 5, 11, 17):
            for multiplier in (0, 1, 2, 7):
                for count in (0, 1, 2, 3, 8, 17):
                    with self.subTest(
                        modulus=modulus, multiplier=multiplier, count=count
                    ):
                        summary = prove(count, multiplier, modulus)
                        scale, offset = int(summary["scale"]), int(summary["offset"])
                        for seed in range(modulus):
                            value = seed
                            for remaining in range(count, 0, -1):
                                value = (value * multiplier + remaining - 1) % modulus
                            self.assertEqual((scale * seed + offset) % modulus, value)

    def test_invalid_or_unsafe_parameters_refuse(self):
        for args in ((-1, 31, 256), (1, 31, 0), (1, -1, 256), (2, 31, 1 << 63)):
            with self.subTest(args=args), self.assertRaises(ValueError):
                prove(*args)


@unittest.skipUnless(os.environ.get("SPX"), "set SPX to a trusted compiler")
class LiveFold(unittest.TestCase):
    def test_fixture_proof_refusals_and_receipt(self):
        original = FIXTURE.read_text()
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            source = root / "fold.spx"

            def run(text, code, *extra):
                source.write_text(text)
                proc = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        HERE / "prove_fold.py",
                        "--compiler",
                        os.environ["SPX"],
                        "--scratch",
                        root,
                        "--source",
                        source,
                        "--root",
                        "folds.fold",
                        *extra,
                    ],
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(
                    proc.returncode, code, (proc.stderr, proc.stdout[-900:])
                )
                if code == 2:
                    self.assertEqual(proc.stdout, b"")
                    self.assertTrue(proc.stderr)
                    return None
                self.assertEqual(proc.stderr, b"")
                return proc.stdout

            raw = run(original, 0)
            report = json.loads(raw)
            self.assertEqual(report["status"], "proved")
            self.assertEqual(report["authority"], "none")
            self.assertFalse(report["runtime_limits_proved"])
            scale, offset = (int(report["proof"][key]) for key in ("scale", "offset"))
            self.assertEqual((scale, offset), (2087100417, 4161258112))
            self.assertEqual(
                [(scale * seed + offset) % (1 << 32) for seed in (1, 17)],
                [1953391233, 987259537],
            )
            receipt = root / "receipt.json"
            receipt.write_bytes(raw)
            self.assertEqual(run(original, 0, "--verify", receipt), raw)
            run(original + "\n", 2, "--verify", receipt)
            run(original, 2, "--max-bytes", str(len(raw) - 1))
            for changed in (
                original.replace("acc * 31", "acc * 9223372036854775807"),
                original.replace("count = count - 1;", "count = count - 2;"),
                original.replace(
                    "acc = (acc * 31 + count)", "acc = (acc * 31 + count + seed)"
                ),
            ):
                with self.subTest(changed=changed):
                    self.assertNotEqual(changed, original)
                    run(changed, 2)


if __name__ == "__main__":
    unittest.main()
