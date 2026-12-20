"""Integer boundaries and negative controls for exact law costs."""

from copy import deepcopy
from unittest import TestCase, main
from unittest.mock import patch

import law_cost as cost
from common import CheckedFailure, dumps, strict_json


class Cost(TestCase):
    def setUp(self):
        self.raw = (cost.ROOT / "update-tokens.json").read_bytes()
        self.doc = strict_json(self.raw, "test")

    def test_inclusive(self):
        for base in (10000, 11000, 10**30):
            edge = base * 11 // 10
            for x, result in ((edge - 1, False), (edge, True), (edge + 1, True)):
                self.assertEqual(cost.increased(base, x, 1000, 1000), result)
        self.assertTrue(cost.increased(0, 100, 1000, 100))
        self.assertFalse(cost.increased(0, 99, 1000, 100))
        self.assertFalse(cost.increased(0, 0, 0, 0))
        self.assertFalse(cost.increased(100, 100, 0, 0))
        with self.assertRaises(CheckedFailure):
            cost.increased(1, 2, -1, 0)

    def test_lower_total_can_hide_a_regression(self):
        name = "o200k_base"
        cell = self.doc["densities"][0][name]
        before = cell["ordinary"]
        cell["update"]["sent"] = before["sent"] * 2
        cell["update"]["total"] = cell["update"]["sent"] + cell["update"]["received"]
        result = cost.compare(self.doc, "ordinary", "update")
        self.assertLess(
            result["totals"][name]["update"]["total"], result["totals"][name]["ordinary"]["total"]
        )
        self.assertIn(
            (name, 1, "sent"),
            [(r["encoding"], r["density"], r["metric"]) for r in result["regressions"]],
        )

    def test_drift(self):
        with patch.object(cost, "measure", return_value=self.doc):
            self.assertEqual(cost.verified(self.raw), self.doc)
            for key in ("baseline", "updates", "densities"):
                with self.assertRaises(CheckedFailure):
                    cost.verified(dumps(dict(self.doc, **{key: None})))
            for key, value in (("calls", True), ("total", 0), ("sent", 0)):
                wrong = deepcopy(self.doc)
                wrong["densities"][0]["cl100k_base"]["update"][key] = value
                with self.assertRaises(CheckedFailure):
                    cost.verified(dumps(wrong))
            with self.assertRaises(CheckedFailure):
                cost.verified(b'{"x":1,"x":2}')
            with self.assertRaises(CheckedFailure):
                cost.compare(self.doc, "ordinary", "ordinary")


if __name__ == "__main__":
    main()
