"""Controls for the cross-generator coverage denominator and map replay."""

from itertools import product
import unittest
import integer_trial as t


class Coverage(unittest.TestCase):
    def test_denominators(self):
        for name, values in t.BOUNDARY.items():
            n = len(values)
            for equal, expected in [(False, 6 * n * n), (True, 5 * n * n + n)]:
                vectors = [
                    list(v)
                    for v in product(values, repeat=4)
                    if not equal or v[0] == v[1]
                ]
                scores = t.score(vectors, equal)["inventories"][name]
                self.assertEqual(
                    (
                        scores["singles"],
                        scores["pairs"],
                        scores["gaps"],
                        scores["feasible_pairs"],
                    ),
                    (4 * n, expected, 0, expected),
                )

    def test_interior_and_repeated_values(self):
        a = [0, 2, 10, 100]
        r = t.score([a, a], False)
        self.assertEqual((r["distinct"], r["executions"]), (1, 2))
        self.assertEqual(r["inventories"]["shared"]["pairs"], 0)
        self.assertEqual(r["inventories"]["vera"]["pairs"], 6)
        self.assertEqual(r["inventories"]["semaprax"]["outside"], 2)

    def test_invalid_trial(self):
        for arg in ([0, 1, 2, 3], [0, 0, True, 0], [0, 0, 2**63, 0], [1]):
            with self.assertRaises(ValueError):
                t.score([arg], True)

    def test_state_and_gap_bindings(self):
        row = dict(
            id="f",
            status="incomplete",
            parameters=[],
            packing={},
            targets=[dict(target=[], status="unknown", covered_by=[], queried=True)],
            trials=[],
        )
        doc = dict(
            schema="semaprax.packed-pair-trials.v1",
            authority="none",
            status="incomplete",
            rows=[row],
        )
        compact = t.pair_trials.render(doc, True, 4096, None)
        wire = t.trial_map.render(doc)
        t.verify_map(doc, compact, wire, True)
        with self.assertRaises(ValueError):
            t.verify_map(doc, compact, wire.replace(b'"2"', b'"3"'), True)
        bad = t.m.decode(compact)
        bad["rows"][0]["gaps"] = []
        with self.assertRaises(ValueError):
            t.verify_map(doc, t.review.encode(bad), wire, True)
