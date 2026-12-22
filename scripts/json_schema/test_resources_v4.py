"""Compiler-free tests for bundled resource resolution."""

import unittest
from types import SimpleNamespace

from admission import Refusal, pointer
from resources_v4 import resolve


def graph(root):
    nodes = {}

    def visit(node, path):
        nodes[path] = node
        if not isinstance(node, dict):
            return
        for keyword in ("$defs", "properties"):
            for name, child in node.get(keyword, {}).items():
                visit(child, pointer(pointer(path, keyword), name))
        for keyword in ("allOf", "anyOf"):
            for i, child in enumerate(node.get(keyword, [])):
                visit(child, pointer(pointer(path, keyword), i))

    visit(root, "")
    return SimpleNamespace(nodes=nodes, edges={p: [] for p in nodes}, refs={})


def bundle():
    return {
        "$id": "https://example.com/suite/derived",
        "$ref": "./base",
        "$defs": {
            "derived": {"$dynamicAnchor": "addons", "properties": {"x": True}},
            "base": {
                "$id": "./base",
                "$dynamicRef": "#addons",
                "$defs": {"default": {"$dynamicAnchor": "addons"}},
            },
        },
    }


class Resources(unittest.TestCase):
    def test_dynamic_override_and_edges(self):
        schema = graph(bundle())
        resolve(schema)
        self.assertEqual(
            schema.refs, {"": "/$defs/base", "/$defs/base": "/$defs/derived"}
        )
        self.assertEqual(schema.edges[""], ["/$defs/base"])
        self.assertEqual(schema.edges["/$defs/base"], ["/$defs/derived"])

    def test_static_anchor_and_local_resource_pointer(self):
        value = bundle()
        del value["$defs"]["derived"]["$dynamicAnchor"]
        value["$defs"]["base"]["properties"] = {"x": {"$ref": "#/$defs/default"}}
        schema = graph(value)
        resolve(schema)
        self.assertEqual(schema.refs["/$defs/base"], "/$defs/base/$defs/default")
        self.assertEqual(
            schema.refs["/$defs/base/properties/x"], "/$defs/base/$defs/default"
        )

    def test_rejects_ambiguous_and_invalid_references(self):
        variants = []
        v = bundle()
        v["$ref"] = "#/$defs/base"
        variants.append(v)
        v = bundle()
        v["$defs"]["base"]["$dynamicRef"] = "#missing"
        variants.append(v)
        v = bundle()
        v["$defs"]["base"]["$ref"] = "#"
        variants.append(v)
        v = bundle()
        v["$defs"]["base"]["$id"] = "https://other.example/base"
        variants.append(v)
        v = bundle()
        v["$id"] = "https://[bad"
        variants.append(v)
        v = bundle()
        v["$id"] = None
        variants.append(v)
        v = bundle()
        v["$id"] = "https://example.com/\npath"
        variants.append(v)
        v = bundle()
        v["$defs"]["derived"]["$ref"] = "./base"
        variants.append(v)
        v = bundle()
        v["$ref"] = "https://other.example/base"
        variants.append(v)
        v = bundle()
        v["$defs"]["another"] = {"$dynamicAnchor": "addons"}
        variants.append(v)
        v = bundle()
        v["$defs"]["base"]["$defs"]["default"]["$id"] = "./nested"
        variants.append(v)
        for value in variants:
            with self.subTest(value=value), self.assertRaises(Refusal):
                resolve(graph(value))
