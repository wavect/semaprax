"""Contract row reuse must preserve the exact cold comparison and its work limits."""

import copy
import unittest
from unittest.mock import patch

import against
import review
from test_against import inventory
from test_strength import boolean


class ContractReuse(unittest.TestCase):
    def setUp(self):
        self.cache = against._RowCache()
        self.old = inventory("a", "b")

    def compare(self, edits, changed=False, unique=False):
        args = (self.old, edits, changed, unique)
        expected = against.compare(*args)
        actual = against.compare(*args, cache=self.cache)
        self.assertEqual(review.encode(actual), review.encode(expected))
        return actual

    def test_isolated_rows_and_context(self):
        self.compare(self.old)["rows"][0]["id"] = "corrupt"
        edits = copy.deepcopy(self.old)
        edits["a"]["body"]["value"] = "30"
        with patch.object(against, "row", wraps=against.row) as count:
            self.compare(edits)
            self.assertEqual(count.call_count, 2)  # cold oracle only
        self.assertEqual(self.cache.hits, 2)
        self.compare(edits, changed=True)
        self.compare(edits, unique=True)
        self.assertEqual(self.cache.hits, 2)
        edits["a"]["ensures_graph"] = [boolean(False)]
        self.assertNotEqual(self.compare(edits)["status"], "compatible")

    def test_changed_budget_and_prefix_work(self):
        first = self.compare(self.old)
        self.assertGreater(first["work_upper"], 0)
        self.compare({"b": self.old["b"]})
        self.assertEqual(self.cache.hits, 0)
        with patch.object(against, "MAX_WORK", 0):
            self.assertEqual(self.compare(self.old)["status"], "inconclusive")
        self.assertEqual(self.cache.hits, 0)
        self.assertEqual(first, self.compare(self.old))
        self.assertEqual(self.cache.hits, 2)

    def test_reject_incomplete_and_bound_storage(self):
        with patch.object(self.cache, "LIMIT", 1):
            self.compare(self.old)
            self.assertEqual(self.cache.bytes, 0)
        with patch.object(self.cache, "COUNT", 1):
            self.compare(self.old)
            self.assertEqual(len(self.cache.rows), 1)
        self.cache = against._RowCache()
        edits = copy.deepcopy(self.old)
        for n in edits.values():
            n["effects"] = ["io"]
        self.assertEqual(self.compare(edits)["status"], "breaking")
        self.assertEqual(self.cache.bytes, 0)


if __name__ == "__main__":
    unittest.main()
