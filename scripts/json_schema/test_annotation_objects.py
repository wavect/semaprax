"""Focused object annotation emission and runtime fixtures."""

import unittest

from diagnostic_flow import Flow

from annotation_objects import emit_properties


class FakeGenerator(Flow):
    def literal(self, key, pos):
        return f"key({key!r}, {pos})"

    def pattern(self, text, pos):
        return f"pattern({text!r}, {pos})"

    def use(self, name):
        return name

    def call(self, path, arg):
        return f"call({path}, {arg})"


class AnnotationObjects(unittest.TestCase):
    def render(self, node, sources):
        return "\n".join(emit_properties(FakeGenerator(), node, "", sources))

    def test_conditional_coverage_and_schema_call(self):
        node = {"properties": {"z": True}, "unevaluatedProperties": {"type": "string"}}
        source = self.render(
            node,
            [
                ("true", node, ""),
                ("branch_ok", {"patternProperties": {"^a": True}}, "/anyOf/0"),
            ],
        )
        self.assertIn("err == 0 && tag == 1", source)
        self.assertIn("true && (key('z', cursor))", source)
        self.assertIn("branch_ok && (pattern('^a', cursor))", source)
        self.assertIn(
            "call(/unevaluatedProperties, member_value(input, cursor))", source
        )

    def test_successful_inner_fallback_covers_all_but_current_does_not(self):
        node = {"unevaluatedProperties": False}
        source = self.render(
            node,
            [
                ("true", node, ""),
                ("inner_ok", {"unevaluatedProperties": False}, "/allOf/0"),
                ("extra_ok", {"additionalProperties": False}, "/allOf/1"),
            ],
        )
        self.assertIn("!((inner_ok) || (extra_ok))", source)
        self.assertIn(
            "call(/unevaluatedProperties, member_value(input, cursor))", source
        )
        self.assertNotIn("(true)", source)

    def test_true_fallback_needs_no_scan(self):
        node = {"unevaluatedProperties": True}
        self.assertEqual(self.render(node, [("true", node, "")]), "")
