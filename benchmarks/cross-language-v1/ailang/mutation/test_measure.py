"""Offline controls for the fixed, bounded AILANG assertion sources."""

import unittest
import measure


class FixedSources(unittest.TestCase):
    def test_matched_assertions_use_actual_choose(self):
        for variant in ("baseline", "mutation", "equivalent"):
            weak = measure.ailang_source(variant, "weak")
            strong = measure.ailang_source(variant, "strong")
            self.assertIn(b"pure func choose(x: int)", weak)
            self.assertIn(b"choose(0) == 10", weak)
            self.assertIn(b"choose(1) == 20", strong)
        self.assertIn(b"else 20", measure.ailang_source("baseline", "weak"))
        self.assertIn(b"else 21", measure.ailang_source("mutation", "weak"))
        self.assertIn(
            b"0 == x then 10 else 20", measure.ailang_source("equivalent", "weak")
        )
        with self.assertRaises(ValueError):
            measure.ailang_source("wrong", "weak")
        with self.assertRaises(ValueError):
            measure.ailang_source("baseline", "wrong")
