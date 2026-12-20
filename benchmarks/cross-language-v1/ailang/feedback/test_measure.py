"""Controls for complete, ordered interactive feedback histories."""

import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location(
    "feedback", Path(__file__).with_name("measure.py")
)
f = importlib.util.module_from_spec(spec)
spec.loader.exec_module(f)


class Controls(unittest.TestCase):
    def test_histories_are_distinct_and_exactly_reconstructed(self):
        for language in ("semaprax", "ailang"):
            states, frames = f.history(language)
            self.assertEqual(len(states), 32)
            self.assertEqual(len(set(states)), 32)
            for i, state in enumerate(states):
                self.assertIn(f"score{i}".encode(), state)
                self.assertIn(b"true" if i % 2 else b"1", state)
            self.assertEqual(len(frames), 32)
            for i in range(1, 32):
                self.assertEqual(
                    f.r.resident.decode(frames[i])[0], f.m.sha(states[i - 1])
                )

    def test_missing_late_wrong_and_reordered_replies_refuse(self):
        expected = [f"reply-{i}\n".encode() for i in range(32)]
        f.compare(expected, expected)
        changed = expected.copy()
        changed[30] = b"wrong\n"
        swapped = expected.copy()
        swapped[30], swapped[31] = swapped[31], swapped[30]
        for actual in (expected[:-1], changed, swapped, expected + [b"extra\n"]):
            with self.assertRaises(ValueError):
                f.compare(actual, expected)

    def test_prefix_medians_include_first_frame(self):
        trials = [[i + 1] * 32 for i in range(4)]
        self.assertEqual(f.summaries(trials), {str(i): i * 2.5 for i in range(1, 33)})
        with self.assertRaises(ValueError):
            f.summaries(trials[:-1])
        with self.assertRaises(ValueError):
            f.summaries([*trials[:3], trials[3][:-1]])


if __name__ == "__main__":
    unittest.main()
