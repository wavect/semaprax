"""Offline controls. Requires the four historical commit objects, no checkout or build."""
import importlib.util
from pathlib import Path
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location(
    "opt886_fixture", Path(__file__).resolve().parents[1] / "opt886_fixture.py")
fixture = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(fixture)


class Fixture(unittest.TestCase):
    def test_exact_inputs_and_reversible_corrections(self):
        pins, raw, overlay = fixture.audit()
        self.assertEqual(len(set(fixture.TIPS)), 4)
        self.assertEqual(pins[fixture.VECTORS], "e1c58cacb7db35516b275e76ad825a279e9d25ce")
        self.assertEqual(set(overlay), {fixture.VECTORS, fixture.COPIES})
        self.assertEqual(overlay[fixture.COPIES].replace(fixture.UNUSED, fixture.HOOK),
                         raw[fixture.COPIES])
        after = overlay[fixture.VECTORS]
        self.assertNotIn(fixture.OLD, after)
        self.assertEqual(after.count(b"str_len_bytes(first)==4 && str_len_bytes(last)==2"), 1)
        # Both selectors, physical allocation checks, both C translation units
        # and all three call sites of compile_and_run remain byte-identical.
        boundary = b"fn observe_slot_copies("
        self.assertEqual(after.split(boundary)[1], raw[fixture.VECTORS].split(boundary)[1])
        for extra in (fixture.CHECKPOINT, fixture.REQUEST, fixture.FINAL):
            self.assertEqual(after.count(extra), 1)
            after = after.replace(extra, b"")
        self.assertEqual(after.replace(fixture.NEW, fixture.OLD), raw[fixture.VECTORS])

    def test_only_888_gets_one_reversible_decoder_repair(self):
        _, old_raw, old = fixture.audit("886")
        pins, raw, overlay = fixture.audit("888")
        self.assertEqual({name: pins[name] for name in fixture.COMPATIBILITY}, fixture.COMPATIBILITY)
        self.assertEqual({name: data for name, data in overlay.items() if name != fixture.DECODER}, old)
        repaired = overlay[fixture.DECODER]
        self.assertEqual(repaired.replace(fixture.REPAIRED, fixture.SCAN), raw[fixture.DECODER])
        self.assertIn(b"ExprKind::MethodCall { type_arguments, .. } => {\n"
                      b"            closed &= type_arguments.iter().all(|t| !uses_type(t, variant))", repaired)
        self.assertIn(b"ExprKind::SuperMethod { .. } => {}", repaired)
        self.assertNotIn(fixture.AST, overlay)
        for tip in fixture.TIPS[:2]:
            fixture.validate_overlay(tip, old_raw, old)
            with self.assertRaises(ValueError):
                fixture.validate_overlay(tip, old_raw, overlay)
            with self.assertRaises(ValueError):
                fixture.decoder_inputs(tip)
        for tip in fixture.TIPS[2:]:
            fixture.validate_overlay(tip, raw, overlay)
            with self.assertRaises(ValueError):
                fixture.validate_overlay(tip, raw, old)
            with self.assertRaises(ValueError):
                fixture.validate_overlay(tip, raw, {**overlay, fixture.DECODER: repaired + b" "})

    def test_888_refuses_blob_shape_and_traversal_drift(self):
        tip = fixture.TIPS[2]
        raw = fixture.decoder_inputs(tip)
        rows = fixture.git(fixture.ROOT, "ls-tree", tip, "--", *fixture.COMPATIBILITY)
        for name, oid in fixture.COMPATIBILITY.items():
            with patch.object(fixture, "git", return_value=rows.replace(oid.encode(), b"0" * 40)):
                with self.assertRaisesRegex(ValueError, "AST or decoder drift"):
                    fixture.decoder_inputs(tip)
            with patch.object(fixture, "decoder_inputs", side_effect=[raw, {**raw, name: b""}]):
                with self.assertRaisesRegex(ValueError, "different #888"):
                    fixture.audit("888")
        ast, decoder = raw[fixture.AST], raw[fixture.DECODER]
        for shape in (fixture.METHOD, fixture.SUPER, b"args.get(index),", b"expression.child(next_child)"):
            with self.assertRaisesRegex(ValueError, "AST shape"):
                fixture.decoder_overlay(ast.replace(shape, b""), decoder)
        for changed in (decoder.replace(b"visit_all_nodes", b"visit_calls"),
                        decoder.replace(fixture.SCAN, fixture.REPAIRED), decoder + fixture.SCAN,
                        decoder + b" "):
            with self.assertRaises(ValueError):
                fixture.decoder_overlay(ast, changed)

    def test_refuse_probe_or_selector_drift_and_unrecognized_revision(self):
        with self.assertRaises(ValueError):
            fixture.inventory("HEAD")
        for path in (fixture.VECTORS, fixture.PREFIX + "codec_allocation/probe.c"):
            original = {path: "a" * 40}
            with patch.object(fixture, "inventory", side_effect=[
                original, original, original, {path: "b" * 40}
            ]), self.assertRaisesRegex(ValueError, "input drift"):
                fixture.audit()

    def test_refuse_ambiguous_or_already_corrected_literal(self):
        for source in (fixture.OLD * 2, fixture.NEW):
            with self.assertRaisesRegex(ValueError, "missing or repeated anchor"):
                fixture.corrected(source)


if __name__ == "__main__":
    unittest.main()
