"""Small checks for latency summary and required sample count."""

import unittest
import latency


class SummaryTests(unittest.TestCase):
    def test_summary(self):
        self.assertEqual(
            latency.summarize(list(range(16))),
            {"median_ms": 7.5e-6, "max_ms": 15e-6, "samples_ns": list(range(16))},
        )

    def test_rejects_incomplete_or_negative_samples(self):
        for samples in ([], [-1] * 16):
            with self.assertRaises(ValueError):
                latency.summarize(samples)


if __name__ == "__main__":
    unittest.main()
