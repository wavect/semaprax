"""Controls for source-bound semantic-token reconstruction."""

import copy
import importlib.util
from pathlib import Path
import re
import unittest

spec = importlib.util.spec_from_file_location(
    "token_measure", Path(__file__).with_name("tokens.py")
)
t = importlib.util.module_from_spec(spec)
spec.loader.exec_module(t)


def encoded(source):
    points = []
    declarations = set()
    for match in re.finditer(rb"\bfn (\w+)\(", source):
        start, end = match.span(1)
        declarations.add(start)
        pos = t.e.position(source, start)
        points.append((pos["line"], pos["character"], end - start, 0, 1))
    for match in re.finditer(rb"score\(", source):
        if match.start() not in declarations:
            pos = t.e.position(source, match.start())
            points.append((pos["line"], pos["character"], 5, 0, 0))
    result = []
    line = col = 0
    for a, b, length, kind, modifier in sorted(points):
        result.extend((a - line, b if a != line else b - col, length, kind, modifier))
        line, col = a, b
    return result


def fixture():
    before, after = t.fixtures()
    old, new = encoded(before), encoded(after)
    a, b = "st1:" + "a" * 64, "st1:" + "b" * 64
    legend = {"tokenTypes": ["function"], "tokenModifiers": ["declaration"]}
    return (
        before,
        after,
        legend,
        {"resultId": a, "data": old},
        {"resultId": a, "edits": []},
        {"resultId": b, "edits": [{"start": 0, "deleteCount": len(old), "data": new}]},
        {"resultId": b, "data": new},
    )


class Controls(unittest.TestCase):
    def test_exact_full_and_delta_reconstruction(self):
        args = fixture()
        t.validate_results(*args)
        self.assertEqual(len(args[3]["data"]), 36 * 5)
        self.assertEqual(len(args[6]["data"]), 37 * 5)
        self.assertEqual(
            t.apply_delta(args[3]["data"], args[5]["edits"]), args[6]["data"]
        )

    def test_changed_stale_or_incomplete_responses_refuse(self):
        original = fixture()
        for mutate in (
            lambda a: a[3]["data"].__setitem__(2, 99),
            lambda a: a[4].update(resultId="st1:" + "b" * 64),
            lambda a: a[4].update(edits=[{"start": 0, "deleteCount": 0}]),
            lambda a: a[5]["edits"][0]["data"].pop(),
            lambda a: a[5]["edits"][0].update(start=99999),
            lambda a: a[5].update(resultId="st1:" + "a" * 64),
            lambda a: a[6]["data"].__setitem__(-1, 4),
        ):
            bad = copy.deepcopy(list(original))
            mutate(bad)
            with self.assertRaises(ValueError):
                t.validate_results(*bad)

    def test_overlapping_out_of_order_and_boolean_edits_refuse(self):
        before = [0] * 10
        for edits in (
            [{"start": 4, "deleteCount": 3}, {"start": 6, "deleteCount": 1}],
            [{"start": 6, "deleteCount": 0}, {"start": 1, "deleteCount": 0}],
            [{"start": True, "deleteCount": 0}],
            [{"start": 1, "deleteCount": 0, "data": [True]}],
        ):
            with self.assertRaises(ValueError):
                t.apply_delta(before, edits)


if __name__ == "__main__":
    unittest.main()
