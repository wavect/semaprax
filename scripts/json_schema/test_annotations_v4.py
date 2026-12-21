"""Profile separation, graph bounds and diagnostic custody for annotations."""

from copy import deepcopy
import json
import os
import unittest

import generate as g
import responses
import test_generate
from annotations_v4 import plan


def admit(value):
    return g.Schema(g.encode(value), annotations=True)


class Annotations(unittest.TestCase):
    def refusal(self, value, code, path):
        with self.assertRaises(g.Refusal) as failure:
            admit(value)
        self.assertEqual((failure.exception.code, failure.exception.path), (code, path))

    def test_isolated_profile(self):
        for value in (
            {"unevaluatedItems": False},
            {"unevaluatedProperties": {"type": "boolean"}},
            {"unevaluatedProperties": False, "if": {}, "then": {}},
        ):
            raw = g.encode(value)
            for profile in ({}, {"extended": True}, {"structural": True}):
                with (
                    self.subTest(profile=profile, value=value),
                    self.assertRaises(g.Refusal),
                ):
                    g.Schema(raw, **profile)
            self.assertTrue(admit(value).structural)
        self.refusal({"unevaluatedItems": 1}, "schema", "/unevaluatedItems")
        self.refusal(
            {"unevaluatedProperties": {"typo": 0}},
            "keyword",
            "/unevaluatedProperties/typo",
        )
        self.refusal(
            {"unevaluatedItems": {"$ref": "#/absent"}},
            "missing-reference",
            "/unevaluatedItems/$ref",
        )

    def test_exclude_descendant_instances_and_negative_contexts(self):
        branch = {"properties": {"name": True}}
        value = {
            "$defs": {"other": branch},
            "not": branch,
            "items": branch,
            "properties": {"k": branch},
            "contains": branch,
            "propertyNames": branch,
            "if": branch,
            "dependentSchemas": {"a/~": branch},
            "unevaluatedProperties": False,
        }
        steps = plan(admit(value), "")
        self.assertEqual(
            [step[3] for step in steps], ["", "/if", "/dependentSchemas/a~1~0"]
        )

    def test_distinct_paths_to_one_target_and_shared_rebasing(self):
        value = {
            "$defs": {"common": {"anyOf": [{"properties": {"visible": True}}, False]}},
            "anyOf": [
                {"$ref": "#/$defs/common", "required": [key]} for key in ["a", "b"]
            ],
            "unevaluatedProperties": False,
        }
        shape = admit(value)
        visits = [s[0] for s in plan(shape, "") if s[3] == "/$defs/common"]
        self.assertEqual(visits, [1, 2])
        # Ensure a repeated source with a replayed nested alternative can call
        # only emitted helpers, even above the sharing threshold.
        value["$defs"].update({str(i): {"type": "null"} for i in range(65)})
        value["allOf"] = [{"anyOf": [{"contains": {"type": "null"}}, True]}] * 2
        value["unevaluatedItems"] = False
        gen = g.Generator(admit(value))
        text = gen.source().decode()
        self.assertIn("/allOf/1/anyOf/0/contains", gen.shared)
        for path in gen.shared:
            self.assertNotIn(gen.names[path] + "(input,", text)
        self.assertIn(["type", "/allOf/1/anyOf/0/contains/type"], gen.rows)
        self.assertEqual(text, g.Generator(admit(value)).source().decode())

    def test_annotation_fanout_and_replay_work_are_bounded(self):
        value = {"allOf": [{"allOf": [{}] * 8}] * 8, "unevaluatedItems": False}
        self.refusal(value, "annotation-sources", "")
        # A chain of nested fallback consumers has few syntax nodes, but
        # each successful inner anyOf must be replayed by its ancestors.
        value = {}
        for _ in range(6):
            value = {"anyOf": [{"anyOf": [value]}], "unevaluatedItems": False}
        self.refusal(value, "expansion", "")

    def test_guarded_and_unguarded_root_references(self):
        ref = {"$ref": "#"}
        for value in (
            ref,
            {"allOf": [ref]},
            {"not": ref},
            {"properties": {"x": ref, "y": ref}},
            {"properties": {"x": ref | {"type": "string"}}},
        ):
            self.refusal(value, "cycle", "")
        value = {"items": ref, "unevaluatedItems": False}
        schema = admit(value)
        self.assertEqual(schema.recursive_site, "/items")
        self.assertIn(b"fn descent33(", g.Generator(schema).source())
        value["properties"] = {str(i): {"not": False} for i in range(16)}
        self.refusal(value, "expansion", "")

    def test_table_cannot_cross_versions_or_lose_support(self):
        gen = g.Generator(admit({"unevaluatedItems": {"type": "string"}}))
        source = gen.source()
        report = dict(
            protocol="semaprax.schema.v4",
            schema=g.digest(b"s"),
            source=g.digest(source),
            integer=g.digest(b"i"),
            errors=gen.rows,
            support={key: g.digest(key.encode()) for key in g.SUPPORT},
        )
        pin = report["binding"] = g.digest(g.encode(report))
        raw = g.pack(report)
        self.assertIn(b"spx.schema.4", raw)
        self.assertEqual(g.unpack(raw, pin), report)
        for invalid in [
            raw.replace(b"spx.schema.4", b"spx.schema.3"),
            raw + b" ",
            raw.replace(b"unevaluatedItems", b"items"),
        ]:
            with self.assertRaises(g.Refusal):
                g.unpack(invalid, pin)
        for value in (None, {}, {"decimal_value.spx": g.digest(b"other")}):
            bad = deepcopy(report)
            bad["support"] = value
            with self.assertRaises(g.Refusal):
                responses.sparse(bad, [0])


@unittest.skipUnless(os.environ.get("SPX"), "Set SPX to a compiler path")
class Protocol(unittest.TestCase):
    invoke = test_generate.Protocol.invoke

    def test_cli_and_exact_binding(self):
        raw = b'{"type":"array","allOf":[{"prefixItems":[{"type":"integer"}]},{"contains":{"type":"string"}}],"unevaluatedItems":{"type":"null"}}'
        report = json.loads(self.invoke(raw, "--annotations"))
        self.assertEqual(report["protocol"], "semaprax.schema.v4")
        self.assertEqual(self.invoke(raw, "--annotations", "--table"), g.pack(report))
        pin = report["binding"]
        row = ["type", "/unevaluatedItems/type"]
        code = str(report["errors"].index(row))
        request = ("--annotations", "--explain", pin, code)
        self.assertEqual(json.loads(self.invoke(raw, *request))["path"], row[1])
        self.assertEqual(
            json.loads(self.invoke(raw + b" ", *request, status=1))["error"], "stale"
        )
