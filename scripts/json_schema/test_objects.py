"""Object dependency admission, bounded expansion and deterministic diagnostics."""

import json
import unittest

from admission import Refusal, Schema
from emit import Generator


def schema(**fields):
    return Schema(json.dumps({"type": "object", **fields}).encode())


class ObjectDependencies(unittest.TestCase):
    def refusal(self, fields, code, path):
        with self.assertRaises(Refusal) as failure:
            schema(**fields)
        self.assertEqual((failure.exception.code, failure.exception.path), (code, path))

    def test_dependency_shapes_and_names(self):
        for keyword in ("dependentRequired", "dependentSchemas"):
            with self.subTest(keyword=keyword):
                self.refusal({keyword: []}, keyword, "/" + keyword)
                over = {str(i): [] for i in range(17)}
                self.refusal({keyword: over}, keyword, "/" + keyword)
                key = "界" * 22
                self.refusal({keyword: {key: []}}, "name", f"/{keyword}/{key}")
                self.refusal({keyword: {}, "type": "integer"}, "keyword", "/" + keyword)
        for targets in (True, "b", ["b", "b"], list(map(str, range(17)))):
            self.refusal(
                {"dependentRequired": {"~/": targets}},
                "dependentRequired",
                "/dependentRequired/~0~1",
            )
        for invalid in (False, [], "é" * 33):
            self.refusal(
                {"dependentRequired": {"a": ["b", invalid]}},
                "name",
                "/dependentRequired/a/1",
            )
        self.refusal(
            {"dependentSchemas": {"a": {"type": "bogus"}}},
            "type",
            "/dependentSchemas/a/type",
        )

    def test_names_bounded_across_all_keywords(self):
        triggers = ["é" * 31 + f"{i:02}" for i in range(16)]
        targets = list(map(str, range(16)))
        fields = dict(
            properties=dict.fromkeys(triggers, True),
            required=targets,
            dependentRequired={k: targets for k in triggers},
            dependentSchemas=dict.fromkeys(triggers, False),
        )
        self.assertEqual(len(schema(**fields).edges[""]), 32)
        fields["dependentRequired"][triggers[0]] = ["extra"]
        self.refusal(fields, "object-names", "")

    def test_dependency_edges_participate_in_cycle_check(self):
        rule = {"type": "object", "dependentSchemas": {"a": {"$ref": "#/$defs/o"}}}
        self.refusal({"$defs": {"o": rule}}, "cycle", "/$defs/o")

    def test_decoded_order_and_child_error_pointers(self):
        a = Generator(
            Schema(
                rb'{"type":"object","dependentRequired":{"~/":["z",""],"\u0061":["b"]},"dependentSchemas":{"~/":false,"a":true}}'
            )
        )
        b = Generator(
            schema(
                dependentSchemas={"a": True, "~/": False},
                dependentRequired={"a": ["b"], "~/": ["z", ""]},
            )
        )
        self.assertEqual(a.source(), b.source())
        self.assertEqual(a.rows, b.rows)
        self.assertEqual(
            a.rows[4:],
            [
                ["dependentRequired", "/dependentRequired/a/0"],
                ["dependentRequired", "/dependentRequired/~0~1/0"],
                ["dependentRequired", "/dependentRequired/~0~1/1"],
                ["false", "/dependentSchemas/~0~1"],
            ],
        )
