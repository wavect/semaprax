"""Focused checks of array annotation scan generation."""

import unittest

from diagnostic_flow import Flow

from annotation_arrays import emit_items


class FakeGenerator(Flow):
    def call(self, path, arg="pos"):
        return f"call({path}, {arg})"

    def use(self, name):
        return name


class ArrayAnnotations(unittest.TestCase):
    def emit(self, node, sources):
        return "\n".join(emit_items(FakeGenerator(), node, "", sources))

    def test_positions_matches_and_failed_branches_are_gated(self):
        node = {"prefixItems": [True], "unevaluatedItems": False}
        sources = [
            ("true", node, ""),
            ("branch_ok", {"contains": True, "minContains": 0}, "/anyOf/0"),
            ("other_ok", {"items": False}, "/anyOf/1"),
        ]
        text = self.emit(node, sources)
        self.assertIn("item_index < 1usize", text)
        self.assertIn("branch_ok && (call(/anyOf/0/contains, cursor) == 0)", text)
        self.assertIn("(other_ok)", text)
        self.assertIn("call(/unevaluatedItems, cursor)", text)
        self.assertIn("err == 0 && tag == 2", text)

    def test_successful_inner_fallback_covers_all(self):
        node = {"unevaluatedItems": {"type": "string"}}
        text = self.emit(
            node,
            [("true", node, ""), ("inner_ok", {"unevaluatedItems": False}, "/allOf/0")],
        )
        self.assertIn("!((inner_ok))", text)
        self.assertNotIn("(true)", text)

    def test_true_fallback_needs_no_scan(self):
        self.assertEqual(self.emit({"unevaluatedItems": True}, []), "")
