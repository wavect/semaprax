"""Independent graph reifier admission and mutation controls."""

import copy
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import graph_reify as gr  # noqa: E402


def place(name, identity):
    return {
        "id": identity,
        "kind": "place",
        "type_id": "i64",
        "place": {"root": name, "projections": []},
    }


def graph():
    condition = {
        "id": "condition",
        "kind": "binary",
        "type_id": "bool",
        "op": "<",
        "left": place("p0", "left"),
        "right": place("p1", "right"),
    }
    tail = {
        "id": "tail",
        "kind": "if",
        "type_id": "i64",
        "condition": condition,
        "then": place("p0", "then"),
        "else": place("p1", "else"),
    }
    body = {
        "id": "body",
        "kind": "block",
        "type_id": "i64",
        "statements": [],
        "tail": tail,
    }
    return {
        "schema": "semaprax.graph.v10",
        "nodes": [
            {
                "id": "app.select",
                "kind": "function",
                "persistent": True,
                "return_type_id": "i64",
                "params": [
                    {"id": "p0", "type_id": "i64", "ownership_mode": "value"},
                    {"id": "p1", "type_id": "i64", "ownership_mode": "value"},
                ],
                "effects": [],
                "calls": [],
                "requires_graph": [],
                "ensures_graph": [],
                "body": body,
            }
        ],
    }


class GraphReifierTests(unittest.TestCase):
    def test_select_and_mutation(self):
        tree = gr.reify(graph())
        self.assertEqual(tree, ("choose", "lt", ("x",), ("y",), ("x",), ("y",)))
        self.assertIn("GraphExpr.Op.lt", gr.lean(tree))
        x, y = gr.witness(tree)
        self.assertNotEqual(x, y)

    def test_expression_budget_and_identities(self):
        doc = graph()
        fn = doc["nodes"][0]
        for i in range(25):
            fn["body"] = dict(
                id=f"wrapper{i}",
                kind="block",
                statements=[],
                type_id="i64",
                tail=fn["body"],
            )
        self.assertEqual(gr.reify(doc), gr.reify(graph()))
        fn["body"] = dict(
            id="too_many", kind="block", statements=[], type_id="i64", tail=fn["body"]
        )
        with self.assertRaisesRegex(ValueError, "expression budget"):
            gr.reify(doc)
        for identity in ["condition", "p0", "then"]:
            doc = graph()
            doc["nodes"][0]["body"]["tail"]["else"]["id"] = identity
            with self.assertRaisesRegex(ValueError, "duplicate expression"):
                gr.reify(doc)

    def test_refusals(self):
        variants = []
        for key, bad in [
            ("calls", None),
            ("persistent", "false"),
            ("requires_graph", {}),
            ("effects", ""),
        ]:
            doc = graph()
            doc["nodes"][0][key] = bad
            variants.append(doc)
        doc = graph()
        doc["nodes"][0]["effects"] = ["fs.read"]
        variants.append(doc)
        doc = graph()
        doc["nodes"][0]["params"][1]["id"] = "p0"
        variants.append(doc)
        doc = graph()
        doc["nodes"][0]["body"]["tail"]["condition"]["op"] = "/"
        variants.append(doc)
        doc = graph()
        doc["nodes"][0]["body"]["tail"]["else"]["id"] = "then"
        variants.append(doc)
        doc = graph()
        doc["nodes"][0]["body"]["tail"]["then"]["place"]["root"] = "missing"
        variants.append(doc)
        for doc in variants:
            with self.subTest(doc=doc), self.assertRaises((ValueError, KeyError)):
                gr.reify(doc)
        self.assertEqual(gr.reify(copy.deepcopy(graph())), gr.reify(graph()))


if __name__ == "__main__":
    unittest.main()
