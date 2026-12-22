import copy
import unittest

import linked_rules as rules


def sample():
    return {
        "sources": [{"index": 0}, {"index": 1}],
        "sinks": [{"kind": "return"}],
        "rows": [
            {
                "boundaries": 2,
                "findings": [
                    {"source": 0, "mode": "data", "call": None, "path": []},
                    {"source": 0, "mode": "data", "call": 0, "path": ["x"]},
                    {"source": 1, "mode": "control", "call": 1, "path": []},
                ],
            }
        ],
    }


class RulesTests(unittest.TestCase):
    def setUp(self):
        self.sweep = sample()
        self.labels = [["private", "secret"], []]
        self.allow = [{"data": ["private"], "control": []}]

    def test_counts_all_labels_and_public(self):
        self.assertEqual(
            rules.evaluate(self.sweep, self.labels, self.allow),
            {
                "decision": "deny",
                "visits": [2],
                "routes": [
                    [0, 0, "data", "private", 2, True],
                    [0, 0, "data", "secret", 2, False],
                ],
            },
        )

    def test_empty_classification_is_public(self):
        self.assertEqual(
            rules.evaluate(self.sweep, [[], []], self.allow),
            {"decision": "no_violation", "visits": [2], "routes": []},
        )

    def test_invalid_policies_fail_closed(self):
        for labels in (
            None,
            [[]],
            [[], [], []],
            [["x", "x"], []],
            [["z", "a"], []],
            [[""], []],
            [["bad label"], []],
            [["x" * 65], []],
        ):
            with self.subTest(labels=labels), self.assertRaises(ValueError):
                rules.evaluate(self.sweep, labels, self.allow)
        for allow in (
            [],
            [{"data": []}],
            [{"data": [], "control": [], "extra": []}],
            [{"data": ["x", "x"], "control": []}],
        ):
            with self.subTest(allow=allow), self.assertRaises(ValueError):
                rules.evaluate(self.sweep, self.labels, allow)

    def test_malformed_sweep(self):
        for mutate in (
            lambda s: s["rows"].clear(),
            lambda s: s["rows"][0].update(boundaries=True),
            lambda s: s["rows"][0].update(boundaries=1),
            lambda s: s["rows"][0]["findings"][0].update(source=9),
            lambda s: s["rows"][0]["findings"][0].update(mode="other"),
            lambda s: s["rows"][0]["findings"][0].pop("path"),
        ):
            sweep = copy.deepcopy(self.sweep)
            mutate(sweep)
            with self.assertRaises(ValueError):
                rules.evaluate(sweep, self.labels, self.allow)

    def test_delta_detects_unused_policy_widening_and_flow_changes(self):
        before = rules.evaluate(self.sweep, self.labels, self.allow)
        changed = copy.deepcopy(self.sweep)
        changed["rows"][0]["boundaries"] = 1
        changed["rows"][0]["findings"].pop()
        changed["rows"][0]["findings"].pop()
        labels = [["private"], []]
        allow = [{"data": ["private", "unused"], "control": ["unused"]}]
        after = rules.evaluate(changed, labels, allow)
        self.assertEqual(
            rules.delta(before, after, self.labels, self.allow, labels, allow),
            {
                "widened": [
                    ["allowance_added", 0, "control", "unused"],
                    ["allowance_added", 0, "data", "unused"],
                    ["classification_dropped", 0, None, "secret"],
                ],
                "changes": [
                    [0, 0, "data", "private", 2, 1, True, True],
                    [0, 0, "data", "secret", 2, 0, False, None],
                ],
                "visits": [[0, 2, 1]],
            },
        )

    def test_delta_permission_change(self):
        before = rules.evaluate(self.sweep, self.labels, self.allow)
        allow = [{"data": ["private", "secret"], "control": []}]
        after = rules.evaluate(self.sweep, self.labels, allow)
        change = rules.delta(before, after, self.labels, self.allow, self.labels, allow)
        self.assertEqual(
            change["changes"], [[0, 0, "data", "secret", 2, 2, False, True]]
        )
        self.assertEqual(change["widened"], [["allowance_added", 0, "data", "secret"]])

    def test_delta_rejects_tampered_output(self):
        result = rules.evaluate(self.sweep, self.labels, self.allow)
        bad = copy.deepcopy(result)
        bad["routes"][0][5] = False
        with self.assertRaises(ValueError):
            rules.delta(bad, result, self.labels, self.allow, self.labels, self.allow)


if __name__ == "__main__":
    unittest.main()
