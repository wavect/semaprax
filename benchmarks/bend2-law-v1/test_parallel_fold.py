import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import parallel_fold as fold


class ParallelFoldTests(unittest.TestCase):
    def test_oracle_matches_sequential_recurrence(self):
        for count in (0, 1, 2, 3, 5, 17, 33):
            for seed in (0, 1, 17, 255, -1, 4294967295, 4294967301):
                with self.subTest(count=count, seed=seed):
                    value = seed & 0xFFFFFFFF
                    for remaining in range(count, 0, -1):
                        value = (value * 31 + remaining - 1) & 0xFFFFFFFF
                    self.assertEqual(fold.oracle(count, seed), value)

    def test_expected_keeps_order_of_twelve_million_step_leaves(self):
        leaves, output = fold.expected()
        self.assertEqual(leaves, [1953391233, 987259537])
        self.assertEqual(output, b"2552465940\n")
        self.assertNotEqual(output, b"620202548\n")

    def test_sources_reject_serial_and_pair_drift(self):
        original = fold.sources()
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            for name, text in original.items():
                (root / name).write_text(text)
            with patch.object(fold, "FIXTURES", root):
                self.assertEqual(fold.sources(), original)
                for name in ("plain.spx", "pair.spx", "plain.bend", "pair.bend"):
                    with self.subTest(name=name):
                        path = root / name
                        path.write_text(original[name] + "\n")
                        with self.assertRaisesRegex(
                            ValueError, "serial/parallel difference"
                        ):
                            fold.sources()
                        path.write_text(original[name])


if __name__ == "__main__":
    unittest.main()
