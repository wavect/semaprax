"""Ordered predicate checks on checked-graph fragments."""

from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from result_predicates import admit, assess  # noqa: E402


def expr(kind, t="bool", **fields):
    return dict(kind=kind, type_id=t, ownership_mode="value", **fields)


def place(name, t="i64"):
    return expr("place", t, place=dict(root=name, projections=[]))


def binary(op, left, right, t="bool"):
    return expr("binary", t, op=op, left=left, right=right)


def frame(*conditions, kind="i64", count=1):
    return dict(
        id="f",
        kind="function",
        effects=[],
        params=[
            dict(id=str(i), type_id=kind, ownership_mode="value") for i in range(count)
        ],
        result_id="r",
        result=dict(id="r", type_id=kind, ownership_mode="value"),
        return_type_id=kind,
        requires_graph=[],
        ensures_graph=[dict(c, id=f"post{i}") for i, c in enumerate(conditions)],
        # Neither admission nor substitution can run this body.
        body=expr("unsupported", kind),
    )


class Predicates(unittest.TestCase):
    def setUp(self):
        self.true = expr("bool", value=True)
        self.false = expr("bool", value=False)
        zero = expr("int", "i64", value="0")
        self.trap = binary("==", binary("/", zero, zero, "i64"), zero)
        self.same = binary("==", place("r"), place("0"))

    def test_exact_result_and_first_rejection(self):
        nodes = {"f": frame(self.true, self.same, self.trap)}
        self.assertEqual(
            assess(nodes, "f", ["100"], "101"),
            dict(status="rejected", index=1, clause="post1"),
        )
        self.assertEqual(
            assess(nodes, "f", ["100"], "100"),
            dict(status="inconclusive", reason="arithmetic"),
        )
        nodes["f"]["ensures_graph"].pop()
        for value in ("100", str(-(2**63)), str(2**63 - 1)):
            self.assertEqual(
                assess(nodes, "f", [value], value), dict(status="accepted")
            )

    def test_admission_checks_only_preconditions(self):
        node = frame(self.true)
        nodes = {"f": node}
        self.assertEqual(admit(nodes, "f", ["0"]), dict(status="accepted"))
        node["requires_graph"] = [
            dict(self.false, id="pre0"),
            dict(self.trap, id="pre1"),
        ]
        self.assertEqual(
            admit(nodes, "f", ["0"]), dict(status="rejected", index=0, clause="pre0")
        )
        self.assertEqual(assess(nodes, "f", ["0"], "0"), dict(status="accepted"))
        node["requires_graph"].pop(0)
        self.assertEqual(admit(nodes, "f", ["0"])["reason"], "arithmetic")

    def test_eight_booleans_and_lazy_or(self):
        pred = binary(
            "||", binary("==", place("r", "bool"), place("7", "bool")), self.trap
        )
        nodes = {"f": frame(pred, kind="bool", count=8)}
        args = ["false"] * 7 + ["true"]
        self.assertEqual(assess(nodes, "f", args, "true"), dict(status="accepted"))
        self.assertEqual(assess(nodes, "f", args, "false")["reason"], "arithmetic")
        self.assertEqual(assess(nodes, "f", args, "1")["status"], "inconclusive")

    def test_nested_contract_failure_and_recursion(self):
        call = expr("call", "i64", callee="g", args=[place("r")], id="invoke")
        helper = dict(frame(self.false), id="g", body=place("0"))
        nodes = {"f": frame(binary("==", call, place("0"))), "g": helper}
        self.assertEqual(assess(nodes, "f", ["1"], "1")["reason"], "nested_failure")
        helper["ensures_graph"] = []
        self.assertEqual(assess(nodes, "f", ["1"], "1")["status"], "accepted")
        call["callee"] = "f"
        self.assertEqual(assess(nodes, "f", ["1"], "1")["status"], "inconclusive")

    def test_invalid_spellings_shapes_and_unsupported_clauses(self):
        nodes = {"f": frame(self.true)}
        for bad in (True, 1, "true", "-0", "00", "+1", "1_0", "１", str(2**63)):
            with self.subTest(bad=bad):
                self.assertEqual(
                    assess(nodes, "f", ["1"], bad)["status"], "inconclusive"
                )
                self.assertEqual(
                    assess(nodes, "f", [bad], "1")["status"], "inconclusive"
                )
        for bad in (
            frame(),
            frame(expr("unsupported")),
            frame(self.true, count=9),
            dict(frame(self.true), result_id="other"),
            dict(frame(self.true), return_type_id="bool"),
            dict(frame(self.true), effects=["io"]),
            dict(frame(self.true), ensures_graph=[self.true]),
            dict(frame(self.true), ensures_graph=[dict(self.true, id="a")] * 2),
        ):
            self.assertEqual(
                assess({"f": bad}, "f", ["1"], "1")["status"], "inconclusive"
            )
