"""Unit checks for identity preservation and paired totals."""

import unittest
import canonical


class CanonicalTests(unittest.TestCase):
    def test_identities(self):
        self.assertEqual(canonical.ids(b'@id("z") @id("a")'), ["a", "z"])
        with self.assertRaises(ValueError):
            canonical.ids(b'@id("a") @id("a")')

    def test_totals_separate_edits(self):
        units = {"bytes": 1, "cl100k_base": 2, "o200k_base": 3}
        row = {key: units for key in ("canonical", "compact", "thera", "thera_compact")}
        result = canonical.totals({"x": row, "x-edited": row})
        self.assertEqual(result["original"]["compact"], units)
        self.assertEqual(result["edited"]["thera"], units)


if __name__ == "__main__":
    unittest.main()
