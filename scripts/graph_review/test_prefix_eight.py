"""Independent checks and receipt tampering controls for the byte-prefix audit."""

import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
HAS_Z3 = importlib.util.find_spec("z3") is not None
if HAS_Z3:
    import prefix_eight as subject


@unittest.skipUnless(HAS_Z3, "requires z3")
class PrefixEight(unittest.TestCase):
    def test_reference_all_positions_and_domains(self):
        for i in range(8):
            with self.subTest(position=i):
                self.assertEqual(subject.count_prefix(0, 1 << (8 * i)), i)
                self.assertEqual(
                    subject.count_prefix(
                        (1 << 64) - 1, ((1 << 64) - 1) ^ (255 << (8 * i))
                    ),
                    i,
                )
        for a, b in [(0, 0), (-1, 0), (0, 1 << 64)]:
            with self.assertRaises(ValueError):
                subject.count_prefix(a, b)

    def test_solver_and_weakened_controls(self):
        report = subject.audit()
        self.assertEqual([r["actual"] for r in report["cases"]], list(range(8)))
        self.assertEqual(
            [r["weakened"]["removed_clause"] for r in report["cases"][1:]],
            list(range(7)),
        )
        self.assertTrue(all(v == "unsat" for v in report["claims"].values()))

    def test_receipt_replay_and_tamper(self):
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "receipt.json"
            path.write_bytes(subject.encoded(subject.audit()))
            command = [
                sys.executable,
                "-I",
                "-B",
                subject.__file__,
                "--verify",
                str(path),
            ]
            good = subprocess.run(command, capture_output=True, timeout=180)
            self.assertEqual(good.returncode, 0, good.stderr)
            self.assertEqual(good.stdout, path.read_bytes())
            tampered = json.loads(path.read_bytes())
            tampered["cases"][0]["actual"] = 1
            path.write_text(json.dumps(tampered))
            bad = subprocess.run(command, capture_output=True, timeout=180)
            self.assertEqual(bad.returncode, 2)
            self.assertFalse(bad.stdout)


if __name__ == "__main__":
    unittest.main()
