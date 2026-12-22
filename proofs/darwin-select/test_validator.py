"""Synthetic decoder and graph controls, independent of production compilation."""

import unittest
from pathlib import Path
import sys
import z3

sys.path.insert(0, str(Path(__file__).resolve().parent))
import validator as v


def place(name):
    return {
        "kind": "place",
        "type_id": "i64",
        "place": {"root": name, "projections": []},
    }


def graph():
    a, b = place("a"), place("b")
    condition = {"kind": "binary", "type_id": "bool", "op": "<", "left": a, "right": b}
    body = {
        "kind": "if",
        "type_id": "i64",
        "condition": condition,
        "then": a,
        "else": b,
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
                    {"id": "a", "type_id": "i64", "ownership_mode": "value"},
                    {"id": "b", "type_id": "i64", "ownership_mode": "value"},
                ],
                "effects": [],
                "calls": [],
                "requires_graph": [],
                "ensures_graph": [],
                "body": body,
            }
        ],
    }


class ValidatorTests(unittest.TestCase):
    def test_select_and_mutation(self):
        words = [0xEB01001F, 0x9A81B000, 0xD65F03C0]
        self.assertEqual(v.validate(graph(), words), "unsat")
        x, y = z3.BitVecs("test_x test_y", 64)
        changed = words.copy()
        changed[1] ^= 1 << 12
        self.assertEqual(
            v.solve(v.machine(changed, x, y) != v.graph_value(graph(), x, y), z3.sat),
            "sat",
        )

    def test_uninitialized_and_unsupported_instructions_refuse(self):
        x, y = z3.BitVecs("test_x test_y", 64)
        for words in (
            [0xEB02001F, 0x9A81B000, 0xD65F03C0],
            [0xD503201F, 0xD65F03C0],
            [0xEB01001F],
        ):
            with self.subTest(words=words), self.assertRaises((ValueError, KeyError)):
                v.machine(words, x, y)

    def test_forbidden_graph_effect_and_operation(self):
        node = graph()
        node["nodes"][0]["effects"] = ["fs.read"]
        with self.assertRaises(ValueError):
            v.graph_value(node, z3.BitVec("a", 64), z3.BitVec("b", 64))
        node = graph()
        node["nodes"][0]["body"]["condition"]["op"] = "/"
        with self.assertRaises(ValueError):
            v.graph_value(node, z3.BitVec("a", 64), z3.BitVec("b", 64))


if __name__ == "__main__":
    unittest.main()
