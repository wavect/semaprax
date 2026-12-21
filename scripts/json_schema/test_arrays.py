"""Admission, graph and diagnostic order for generated JSON array validators."""

import json
import unittest

from admission import Refusal, Schema
from emit import Generator


def schema(**keywords):
    return Schema(json.dumps({"type": "array", **keywords}).encode())


class ArrayRules(unittest.TestCase):
    def refusal(self, keywords, code, path):
        with self.assertRaises(Refusal) as failure:
            schema(**keywords)
        self.assertEqual((failure.exception.code, failure.exception.path), (code, path))

    def test_positions_and_predicate_are_bounded_children(self):
        node = schema(prefixItems=[True] * 8, items=False, contains={"type": "null"})
        children = [f"/prefixItems/{i}" for i in range(8)] + ["/items", "/contains"]
        self.assertEqual(node.edges[""], children)
        self.assertEqual(node.costs[""], (11, 2))
        for bad in (None, {}, [], [False] * 9):
            with self.subTest(prefix=bad):
                self.refusal({"prefixItems": bad}, "prefixItems", "/prefixItems")
        self.refusal({"prefixItems": [True, 1]}, "schema", "/prefixItems/1")
        for key in ("items", "contains"):
            self.refusal({key: []}, "schema", "/" + key)

    def test_match_bounds(self):
        schema(contains=False, minContains=0, maxContains=65535)
        for key in ("minContains", "maxContains"):
            self.refusal({key: 1}, "contains-required", "/" + key)
            for bad in (-1, 65536, False, "1"):
                with self.subTest(keyword=key, bad=bad):
                    self.refusal({"contains": True, key: bad}, "bound", "/" + key)

    def test_nested_paths_and_error_order(self):
        nested = {
            "type": "array",
            "prefixItems": [False],
            "items": False,
            "contains": True,
            "minContains": 0,
            "maxContains": 1,
            "minItems": 1,
            "maxItems": 2,
        }
        gen = Generator(schema(prefixItems=[nested], contains=False))
        gen.source()
        self.assertIn(["contains", "/contains"], gen.rows)
        base = "/prefixItems/0/"
        errors = [(key, path) for key, path in gen.rows if path.startswith(base)]
        self.assertEqual(
            errors,
            [
                ("type", base + "type"),
                ("minItems", base + "minItems"),
                ("maxItems", base + "maxItems"),
                ("minContains", base + "minContains"),
                ("maxContains", base + "maxContains"),
                ("false", base + "prefixItems/0"),
                ("false", base + "items"),
            ],
        )
