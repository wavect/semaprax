"""Reject shifted, overlapping, forged and partial repair observations."""

import copy
import unittest
import compare


class Repair(unittest.TestCase):
    def test_exact_hash_and_ranges(self):
        src = b"# first\n# second\n"
        expected = b"// first\n// second\n"
        p = {
            "candidate_sha256": compare.m.sha(expected),
            "edits": [[0, 1, "//", "SPX-P001"], [8, 9, "//", "SPX-P001"]],
        }
        self.assertEqual(compare.rebuild(src, p), expected)
        for k, bad in enumerate((True, 0, "#", "SPX-E102")):
            changed = copy.deepcopy(p)
            changed["edits"][1][k] = bad
            with self.assertRaises(ValueError):
                compare.rebuild(src, changed)
        for rows in ([], p["edits"][:1], p["edits"] * 2, list(reversed(p["edits"]))):
            with self.assertRaises(ValueError):
                compare.rebuild(src, {**p, "edits": rows})
        with self.assertRaises(ValueError):
            compare.rebuild(src + b" ", p)

    def test_matched_failures(self):
        for blocked in (True, False):
            a, b = compare.files(8, blocked)
            for raw in (a, b):
                self.assertEqual(raw.count(b"# note "), 8)
                self.assertEqual(b"false" in raw, blocked)
