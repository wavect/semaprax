"""Check list inventory drift, wrong encodings and concrete list execution."""

import importlib.util
import operator
import os
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

HAS_SOLVER = importlib.util.find_spec("z3") is not None
if HAS_SOLVER:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import operation_lists as lists

SPX = Path(os.environ.get("SPX", ""))


def weak_sort(values, path):
    """Forget that the output uses every input position once."""
    added = []
    output = ENCODE_SORT(values, added)
    path.extend(term for term in added if not lists.z3.is_distinct(term))
    return output


if HAS_SOLVER:
    ENCODE_SORT = lists.integers.sorted_elements
    ENCODE_TEXT = lists.texts.Case.term


@unittest.skipUnless(HAS_SOLVER, "local z3-solver required")
class Inventory(unittest.TestCase):
    def test_complete_with_known_representatives(self):
        self.assertEqual(lists.check()["problems"], [])
        self.assertLessEqual(lists.REPRESENTATIVES, {r.name for r in lists.CASES})

    def test_each_operation_needs_a_returning_row(self):
        for key in lists.check()["supported"]:
            remaining = [r for r in lists.CASES if r.key != key or r.failure]
            self.assertIn("missing row " + key, lists.check(remaining)["problems"])

    def test_faults_and_sort_shapes_need_rows(self):
        for key in lists.FAULTING:
            remaining = [r for r in lists.CASES if r.key != key or not r.failure]
            self.assertEqual(
                lists.check(remaining)["problems"], ["missing fault " + key]
            )
        for prefix, problem in (
            ("sort-empty", "missing sort length 0"),
            ("sort-full", "missing sort length 8"),
        ):
            remaining = [r for r in lists.CASES if not r.name.startswith(prefix)]
            self.assertEqual(lists.check(remaining)["problems"], [problem])

    def test_new_operator_and_expression_kind(self):
        with patch.dict(lists.integers.COMPARE, {"%": operator.mod}):
            problems = lists.check()["problems"]
        self.assertIn("missing row text:binary:%:usize", problems)
        self.assertIn("missing row list:binary:%:i64", problems)
        with patch.dict(lists.KINDS, {"list": lists.KINDS["list"] - {"int"}}):
            self.assertEqual(
                lists.check()["problems"], ["review changed expression kind list:int"]
            )

    def test_sort_must_determine_every_element(self):
        def first(encode):
            values, path = lists.ground((2, 1))
            return lists.solve(encode(values, path)[0], path)

        self.assertEqual(first(ENCODE_SORT), dict(kind="returned", value=1))
        self.assertIn("alternative", first(weak_sort))


@unittest.skipUnless(
    HAS_SOLVER and SPX.is_absolute(), "local compiler and z3-solver required"
)
class Live(unittest.TestCase):
    def wrong(self, name):
        report = lists.run(lists.ops.Checker(SPX), [name])
        self.assertEqual(report["status"], "disagreement", report["rows"])
        (row,) = report["rows"]
        return row

    def test_wrong_sort_is_reduced_and_replayed(self):
        with patch.object(
            lists.integers, "sorted_elements", lambda values, path: values
        ):
            checker = lists.ops.Checker(SPX)
            report = lists.run(checker, ["sort-mixed-0"])
            (row,) = report["rows"]
            self.assertEqual(lists.replay(checker, report)["status"], "disagreement")
        self.assertEqual(row["actual"]["value"], lists.LOW)
        self.assertEqual(row["expected"]["value"], 3)
        self.assertEqual(len(row["minimized"]["argument"]), 2)
        self.assertIn("w.sort()", row["minimized"]["source"])
        self.assertEqual(lists.replay(checker, report)["status"], "agreed")
        row["minimized"]["source"] += " "
        with self.assertRaisesRegex(ValueError, "altered fixture"):
            lists.replay(checker, report)

    def test_wrong_prefix_disagrees(self):
        def term(engine, expr, *rest):
            if expr.get("callee") == "core.str.starts_with":
                expr = dict(expr, callee=lists.texts.CONTAINS)
            return ENCODE_TEXT(engine, expr, *rest)

        with patch.object(lists.texts.Case, "term", term):
            row = self.wrong("text-starts-inner")
        self.assertEqual(row["actual"]["value"], 0)
        self.assertEqual(row["expected"]["value"], 1)
        self.assertIn("str_starts_with", row["source"])

    def test_list_operations(self):
        hosts = {
            lane: Path(os.environ[var])
            for lane, var in (("native", "CLANG"), ("wasm", "NODE"))
            if os.environ.get(var)
        }
        report = lists.run(lists.ops.Checker(SPX, hosts=hosts))
        errors = [
            {k: v for k, v in r.items() if k != "source"}
            for r in report["rows"]
            if r["status"] != "agreed"
        ]
        self.assertEqual(report["status"], "agreed", errors[:8])
        self.assertEqual(
            report["totals"]["agreed"],
            len(lists.CASES) + len(lists.REPRESENTATIVES) * len(hosts),
        )
        print(
            len(report["coverage"]),
            "operations,",
            len(lists.CASES),
            "checked rows,",
            report["totals"]["agreed"],
            "agreements",
        )


if __name__ == "__main__":
    unittest.main()
