import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from clauses import review_clauses


def clause(identity, value):
    return {
        "id": identity,
        "kind": "bool",
        "type_id": "bool",
        "ownership_mode": "value",
        "value": value,
    }


def function():
    return {
        "id": "demo.f",
        "kind": "function",
        "requires_graph": [clause("r0", False), clause("r1", True)],
        "ensures_graph": [
            clause("e0", True),
            clause("e1", False),
            {
                "id": "e2",
                "kind": "binary",
                "type_id": "bool",
                "ownership_mode": "value",
                "op": "==",
            },
        ],
    }


class ClauseReview(unittest.TestCase):
    def test_literal_and_unexamined_order(self):
        rows = review_clauses(function())
        self.assertEqual(
            [(r["phase"], r["index"], r["id"], r["finding"]) for r in rows],
            [
                ("requires", 0, "r0", "impossible-admission"),
                ("requires", 1, "r1", "no-op"),
                ("ensures", 0, "e0", "no-op"),
                ("ensures", 1, "e1", "restrictive-postcondition"),
                ("ensures", 2, "e2", "unexamined"),
            ],
        )
        self.assertEqual(
            review_clauses(
                {
                    "id": "f",
                    "kind": "function",
                    "requires_graph": [],
                    "ensures_graph": [],
                }
            ),
            [],
        )

    def test_refuses_malformed_instead_of_guessing(self):
        examples = [None, {}, {"id": "f", "kind": "function", "requires_graph": []}]
        for change in (
            {"value": 1},
            {"type_id": "i64"},
            {"ownership_mode": "own"},
            {"id": ""},
            {"value": None},
            {"extra": 1},
        ):
            node = function()
            node["requires_graph"][0].update(change)
            examples.append(node)
        node = function()
        node["ensures_graph"][0]["id"] = "r0"
        examples.append(node)
        for item in examples:
            with self.subTest(item=item), self.assertRaises(ValueError):
                review_clauses(item)

    @unittest.skipUnless(os.environ.get("SPX"), "SPX compiler not configured")
    def test_real_graph_projection(self):
        executable = Path(os.environ["SPX"])
        self.assertTrue(executable.is_absolute())
        with tempfile.TemporaryDirectory() as work:
            source = Path(work) / "fixture.spx"
            source.write_text(
                'module fixture;\n@id("fixture.f") fn f(x: i64) -> i64 requires false requires true ensures true ensures false ensures result == x { x }\n@id("app.main") fn main() -> i64 { 0 }\n'
            )
            completed = subprocess.run(
                [str(executable), "graph", str(source)],
                capture_output=True,
                timeout=30,
                check=True,
            )
            graph = json.loads(completed.stdout)
            self.assertEqual(graph["schema"], "semaprax.graph.v10")
            function_node = next(
                n
                for n in graph["nodes"]
                if n.get("id") == "fixture.f" and n.get("kind") == "function"
            )
            rows = review_clauses(function_node)
            self.assertEqual(
                [r["finding"] for r in rows],
                [
                    "impossible-admission",
                    "no-op",
                    "no-op",
                    "restrictive-postcondition",
                    "unexamined",
                ],
            )
            self.assertEqual(
                [r["id"] for r in rows],
                [
                    x["id"]
                    for x in function_node["requires_graph"]
                    + function_node["ensures_graph"]
                ],
            )
            self.assertEqual(
                source.read_text(),
                'module fixture;\n@id("fixture.f") fn f(x: i64) -> i64 requires false requires true ensures true ensures false ensures result == x { x }\n@id("app.main") fn main() -> i64 { 0 }\n',
            )


if __name__ == "__main__":
    unittest.main()
