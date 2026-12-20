"""Order-fragment conformance, including finite-domain cross-checks and real graphs."""

import json
from itertools import product
import os
from pathlib import Path
import tempfile
import unittest
from types import SimpleNamespace
import contract_order as order


def model(pre, post, k=1, constants=None):
    return SimpleNamespace(
        pre=pre,
        post=post,
        types=("i64",) * k,
        result="i64",
        size=12,
        constants={order.LO, order.HI} if constants is None else set(constants),
    )


def yes(x):
    return True


class Partition(unittest.TestCase):
    def test_exact_discrete_gap_patterns_against_exhaustive_cartesian_reference(self):
        # Record all pairwise relations, including adjacency to either endpoint.
        def patterns(points, hi, k):
            def pattern(values):
                values = (0, *values, hi)
                return tuple(
                    min(2, max(-2, a - b))
                    for i, a in enumerate(values)
                    for b in values[i + 1 :]
                )

            return {pattern(xs) for xs in product(points, repeat=k)}

        for k in (1, 2, 3):
            for hi in (1, 3, 7, 17, 21):
                reduced = order.representatives([0, hi], k)
                self.assertEqual(
                    patterns(reduced, hi, k), patterns(range(hi + 1), hi, k)
                )

    def test_result_relations_and_local_emptiness_match_brute_force(self):
        points = range(22)

        def shared(env):
            return env[0] < env[1]

        predicates = [
            yes,
            lambda t: t[0] < t[2] < t[1],
            lambda t: t[2] != t[1],
            lambda t: t[2] <= t[0],
        ]
        for a, b in product(predicates, repeat=2):
            left, right = [model(shared, f, 2, [0, 21]) for f in (a, b)]
            obs = order.compare(left, right)
            facts = set()
            for x, y in product(points, repeat=2):
                if x >= y:
                    continue
                old, new = [{z for z in points if f((x, y, z))} for f in (a, b)]
                if not old:
                    facts.add("old_empty_result")
                if not new:
                    facts.add("new_empty_result")
                if old - new:
                    facts.add("removed_result")
                if new - old:
                    facts.add("added_result")
            self.assertEqual(set(obs["witnesses"]), facts)

    def test_endpoints_overlap_and_contradiction(self):
        a = model(yes, yes)
        b = model(lambda x: x[0] < order.HI, lambda t: t[1] == order.LO)
        r = order.compare(a, b)
        self.assertEqual(r["witnesses"]["removed_input"]["args"], [order.HI])
        self.assertEqual(r["status"], "breaking")
        self.assertEqual(
            order.compare(a, model(yes, lambda x: False))["status"], "inconclusive"
        )
        empty = model(lambda x: False, yes)
        self.assertEqual(order.compare(empty, empty)["status"], "inconclusive")
        left = model(lambda x: x[0] == order.HI, yes)
        r = order.compare(b, left)
        self.assertEqual(
            (r["status"], r["inputs"], r["permitted_results_on_shared"]),
            ("inconclusive", "incomparable", "no_overlap"),
        )

    def test_work_cap_precedes_enumeration(self):
        huge = model(lambda _: self.fail("attempted excessive work"), yes, 4, range(40))
        with self.assertRaisesRegex(ValueError, "budget"):
            order.compare(huge, huge)

    def test_boolean_and_equal_integer_do_not_alias(self):
        self.assertNotIn(1, list(order.results([order.LO, order.HI], (True,))))
        a = model(yes, lambda t: t[1] == t[0])
        b = model(yes, yes)
        a.types = b.types = ("bool",)
        a.result = b.result = "bool"
        r = order.compare(a, b)
        self.assertEqual(
            r["witnesses"]["added_result"], {"args": [False], "result": True}
        )
        self.assertEqual(order.compare(b, a)["status"], "compatible")


def source(params="x: i64", pre="x >= 0", post="result >= 1", body="1"):
    return f"""module rates;
@id("rates.rate")
fn rate({params}) -> i64
    requires {pre}
    ensures {post}
{{
    {body}
}}

@id("app.main")
fn main() -> i64 {{ 0 }}
""".encode()


@unittest.skipUnless(os.getenv("SPX"), "set SPX for live contract checks")
class Live(unittest.TestCase):
    def compare(self, old, new):
        with tempfile.TemporaryDirectory() as work:
            a, b = (Path(work) / name for name in ("before.spx", "after.spx"))
            a.write_bytes(old)
            b.write_bytes(new)
            doc = order.generate(Path(os.environ["SPX"]), a, b, "rates.rate")
            self.assertEqual((a.read_bytes(), b.read_bytes()), (old, new))
            return doc

    def test_renamed_parameters_narrowing_and_weakening(self):
        before = source()
        after = source("y: i64", "y > 0", "result >= 0", "0")
        doc = self.compare(before, after)
        self.assertEqual(
            doc["witnesses"],
            {
                "removed_input": {"args": [0]},
                "added_result": {"args": [1], "result": 0},
            },
        )
        full, code = order.render(doc, False)
        self.assertEqual(code, 3)
        brief = json.loads(order.render(doc, True, full)[0])
        self.assertEqual(brief["full_sha256"], order.review.digest(full))
        self.assertEqual(brief["witnesses"], doc["witnesses"])
        for drift in (
            b'{"status":"compatible",' + full[1:],
            full + b" ",
            full.replace(b"integer-order.v1", b"integer-order.v2"),
            full.replace(doc["compiler"].encode(), b"changed"),
        ):
            with self.assertRaisesRegex(ValueError, "stale"):
                order.render(doc, False, drift)
        reversed_doc = self.compare(after, before)
        self.assertEqual(order.render(reversed_doc, False)[1], 0)
        with self.assertRaisesRegex(ValueError, "stale"):
            order.render(reversed_doc, False, full)

    def test_adjacent_result_hole_and_equal_reorder(self):
        a = source("x: i64, y: i64", "x < y", "result > x && result < y", "x")
        b = source("x: i64, y: i64", "y > x", "y > result && x < result", "x")
        doc = self.compare(a, b)
        self.assertEqual(order.render(doc, False)[1], 4)
        args = doc["witnesses"]["new_empty_result"]["args"]
        self.assertEqual(args[1] - args[0], 1)
        self.assertEqual(doc["permitted_results_on_shared"], "equal")

    def test_signed_literals_and_hidden_arithmetic(self):
        old = source(pre="x >= -1")
        new = source(pre="x >= 0")
        self.assertEqual(
            self.compare(old, new)["witnesses"]["removed_input"]["args"], [-1]
        )
        with self.assertRaisesRegex(ValueError, "comparison fragment"):
            self.compare(old, source(pre="x == x || x + 1 > 0"))
        with self.assertRaisesRegex(ValueError, "changed positional types"):
            self.compare(old, source("x: bool", "x == true"))


class ConstantArithmetic(unittest.TestCase):
    @staticmethod
    def literal(value):
        return {
            "kind": "int",
            "type_id": "i64",
            "ownership_mode": "value",
            "value": str(value),
        }

    @classmethod
    def op(cls, op, left, right):
        return {
            "kind": "binary",
            "type_id": "i64",
            "ownership_mode": "value",
            "op": op,
            "left": left,
            "right": right,
        }

    def model(self):
        obj = order.Contract.__new__(order.Contract)
        obj.size = 0
        obj.folded = False
        obj.constants = set()
        obj.slots = {}
        return obj

    def test_checked_constant_operations(self):
        c = self.model()
        for op, left, right, expected in [
            ("+", 1, 2, 3),
            ("-", 1, 2, -1),
            ("*", 3, -2, -6),
            ("/", -7, 3, -2),
            ("%", -7, 3, -1),
        ]:
            value = c.parse(
                self.op(op, self.literal(left), self.literal(right)), "i64"
            )(())
            self.assertEqual(value, expected)
        self.assertTrue(c.folded)
        self.assertIn(-1, c.constants)

    def test_fail_closed_overflow_zero_and_variable(self):
        for expr in (
            self.op("+", self.literal(order.HI), self.literal(1)),
            self.op("/", self.literal(1), self.literal(0)),
            self.op("%", self.literal(order.LO), self.literal(-1)),
            self.op(
                "+",
                {
                    "kind": "place",
                    "type_id": "i64",
                    "ownership_mode": "value",
                    "place": {"root": "x", "projections": []},
                },
                self.literal(1),
            ),
        ):
            with self.assertRaises((ValueError, KeyError)):
                self.model().parse(expr, "i64")


@unittest.skipUnless(os.getenv("SPX"), "set SPX for checked constant arithmetic")
class LiveConstantArithmetic(unittest.TestCase):
    compare = Live.compare

    def test_equivalent_and_changed_bounds(self):
        old = source(pre="x < 3")
        same = self.compare(old, source(pre="x < 1 + 2"))
        self.assertEqual(same["status"], "compatible")
        self.assertEqual(same["profile"], "semaprax.integer-order-constant.v1")
        changed = self.compare(old, source(pre="x < 1 + 1"))
        self.assertEqual(changed["witnesses"]["removed_input"]["args"], [2])
        with self.assertRaises(ValueError):
            self.compare(old, source(pre="x == x || x + 1 > 0"))

    def test_removed_input_matches_checked_interpreter(self):
        import regression

        compiler = Path(os.environ["SPX"])
        before, after = source(pre="x < 1 + 2"), source(pre="x < 1 + 1")
        witness = self.compare(before, after)["witnesses"]["removed_input"]
        self.assertEqual(witness["args"], [2])
        for raw, expected in [(before, "returned"), (after, "failed")]:
            graph, binary = order.review.compile_snapshot(compiler, raw)
            snapshot, nodes, _ = order.impact.checked(graph, raw, binary)
            with tempfile.TemporaryDirectory() as work:
                root = Path(work)
                (root / "probe.spx").write_bytes(raw)
                outcome = regression.evaluate(
                    compiler,
                    root,
                    raw,
                    {"revision": snapshot["revision"]},
                    nodes["rates.rate"],
                    [str(value) for value in witness["args"]],
                )["outcome"]
                self.assertEqual(outcome["kind"], expected)
                if expected == "failed":
                    self.assertEqual(
                        outcome["status"]["domain_id"], "semaprax.contract.v1"
                    )
                    self.assertEqual(outcome["status"]["code"], 1)
