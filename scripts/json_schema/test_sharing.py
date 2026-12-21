"""Check the large-schema optimization independently of runtime fixtures."""

import unittest
from unittest.mock import patch

import generate as g
import scale
import sharing


class Sharing(unittest.TestCase):
    def generate(self, schema):
        generator = g.Generator(g.Schema(g.encode(schema), extended=True))
        return generator, generator.source()

    def test_scale_and_relocation(self):
        obj = scale.envelope()
        self.assertEqual(scale.histogram(obj), scale.TARGET)
        gen, source = self.generate(obj)
        self.assertEqual(len(gen.schema.nodes), 232)
        self.assertEqual(gen.schema.costs[""], (271, 5))
        self.assertEqual(len(gen.rows), 430)
        self.assertGreater(len(gen.shared), 150)
        for path, (target, first, stop, delta) in gen.shared.items():
            self.assertNotIn(target, gen.shared)
            self.assertEqual(gen.schema.nodes[path], gen.schema.nodes[target])
            for i in range(first, stop):
                rule, loc = gen.rows[i]
                self.assertTrue(loc == target or loc.startswith(target + "/"))
                self.assertEqual(gen.rows[i + delta], [rule, path + loc[len(target) :]])
        self.assertNotIn("/$defs/name", gen.shared)
        self.assertEqual(self.generate(obj)[1], source)
        # Compare emitted bytes without changing the validator admission limits.
        with patch.object(sharing, "plan", return_value=({}, gen.rows)):
            plain, unshared = self.generate(obj)
        self.assertEqual(plain.rows, gen.rows)
        self.assertLess(len(source) * 2, len(unshared))

    def test_never_relocate_a_reference_target_or_ancestor(self):
        repeated = {"properties": {"name": {"type": "string"}}}
        defs = {f"d{i}": repeated for i in range(40)}
        obj = {"$defs": defs, "$ref": "#/$defs/d3/properties/name"}
        gen, _ = self.generate(obj)
        self.assertIn("/$defs/d4", gen.shared)
        self.assertNotIn("/$defs/d3", gen.shared)
        self.assertNotIn(gen.schema.refs[""], gen.shared)
        self.assertTrue(
            all(original != "/$defs/d3" for original, *_ in gen.shared.values())
        )

    def test_scalar_kinds_do_not_alias(self):
        defs = {f"d{i}": {"const": v} for i, v in enumerate([False, 0, True, 1] * 16)}
        gen, _ = self.generate({"$defs": defs})
        for path, (original, *_) in gen.shared.items():
            self.assertIs(
                type(gen.schema.nodes[path]["const"]),
                type(gen.schema.nodes[original]["const"]),
            )
