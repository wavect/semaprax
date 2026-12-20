"""Focused checks using the local compiler and explicit Z3."""

from copy import deepcopy
import json
import os
from pathlib import Path
import unittest

import caller_compat as cc
import review

HERE = Path(__file__).parent
FILES = [HERE / "fixtures" / ("delta_" + side + ".spx") for side in ("old", "new")]
IDS = [
    "review." + key
    for key in (
        "ge_to_gt",
        "exact_to_range",
        "reorder_total",
        "contradictory",
        "disjoint",
        "predicate_overflow",
        "lazy_skip",
        "eager_fault",
        "main",
    )
]


class Unknown:
    def solve(self, *_):
        return {"status": "unknown"}


@unittest.skipUnless(
    os.environ.get("SPX") and os.environ.get("SEMAPRAX_LAW_Z3"), "requires local compiler and Z3"
)
class Surface(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.compiler = os.environ["SPX"]
        cls.z3 = os.environ["SEMAPRAX_LAW_Z3"]
        cls.solver = cc.Z3(cls.z3)
        cls.pins = [review.sha(p.read_bytes()) for p in FILES]
        cls.old, cls.new = [review.load_side(source=f, semaprax=cls.compiler)[1] for f in FILES]

    def test_pinned_mixed(self):
        doc = cc.compare(FILES, self.pins, IDS, self.compiler, self.z3)
        rows = {r["id"]: r for r in doc["functions"]}
        self.assertEqual(list(rows), sorted(IDS))
        self.assertEqual(doc["status"], "breaking")
        self.assertEqual(rows[IDS[0]]["replayed"], ["inputs.lost.rejected"])
        self.assertEqual(rows[IDS[1]]["replayed"], ["results.newly_allowed.rejected"])
        self.assertEqual(rows[IDS[2]]["status"], "refines")
        self.assertEqual(rows[IDS[3]]["domains"]["new"], "empty")
        self.assertEqual(rows[IDS[4]]["status"], "breaking")
        self.assertEqual(rows[IDS[5]]["replayed"], ["inputs.lost.fault"])
        self.assertEqual(rows[IDS[6]]["status"], "refines")
        self.assertEqual(rows[IDS[7]]["replayed"], ["inputs.lost.fault"])
        self.assertEqual(rows[IDS[8]]["status"], "refines")
        self.assertNotIn('"values"', json.dumps(doc))
        if os.getenv("SHOW_REVIEW"):
            print(json.dumps(doc, indent=2, sort_keys=True))

    def test_reverse_and_vacuity(self):
        doc = cc.surface(self.new, self.old, IDS[:2], self.solver)
        self.assertEqual(doc["status"], "refines")
        vac = cc.classify(self.new, self.old, IDS[3], self.solver)
        self.assertEqual(vac["reason"], "empty_old_domain")
        impossible = (
            FILES[1].read_bytes().replace(b"result >= x && result <= x + 2", b"result != result")
        )
        graph = cc.graph_ir.load_graph_bytes(
            review.compile_graph(self.compiler, impossible, "bad.spx")
        )
        self.assertEqual(
            cc.classify(self.old, graph, IDS[1], self.solver)["reason"], "empty_result_intersection"
        )

    def test_wider_guard_and_stronger_exit(self):
        # Adapt the two changes from anthropics/rattle#90 to checked i64.
        # The lower bound keeps the admitted input domains nonnegative.
        before = b"""module releases;
@id("api.next")
fn next(x: i64) -> i64
    requires x >= 0
    requires x < 100
    ensures result >= x
{ x + 1 }
@id("app.main")
fn main() -> i64 { next(4) }
"""
        after = before.replace(b"x < 100", b"x < 200").replace(b"result >= x", b"result > x")
        old, new = [
            cc.graph_ir.load_graph_bytes(review.compile_graph(self.compiler, src, "api.spx"))
            for src in (before, after)
        ]
        self.assertEqual(cc.classify(old, new, "api.next", self.solver)["status"], "refines")
        self.assertEqual(
            cc.classify(new, old, "api.next", self.solver)["replayed"],
            ["inputs.lost.rejected", "results.newly_allowed.rejected"],
        )

    def test_refusals(self):
        with self.assertRaises(review.InputError):
            cc.compare(FILES, self.pins[::-1], IDS, self.compiler, self.z3)
        for ids in ([], IDS * 2, ["missing"]):
            with self.assertRaises(review.InputError):
                cc.surface(self.old, self.new, ids, self.solver)
        graph = deepcopy(self.new)
        node = cc.explicit(graph, IDS[0])
        graph["nodes"].remove(node)
        self.assertEqual(cc.classify(self.old, graph, IDS[0], self.solver)["reason"], "removed")
        graph["nodes"].extend([node, node])
        with self.assertRaises(review.InputError):
            cc.surface(self.old, graph, IDS[:1], self.solver)
        graph["nodes"].pop()
        node["params"][0]["name"] = "renamed"
        self.assertEqual(
            cc.classify(self.old, graph, IDS[0], self.solver)["reason"], "signature_changed"
        )
        node["params"][0]["name"] = "x"
        node["effects"] = ["stdout"]
        result = cc.surface(self.old, graph, IDS[:1], self.solver)
        self.assertEqual(result["status"], "unresolved")
        self.assertEqual(result["functions"][0]["status"], "unsupported")
        self.assertEqual(cc.surface(self.old, self.old, IDS[:1], Unknown())["status"], "unresolved")


if __name__ == "__main__":
    unittest.main()
