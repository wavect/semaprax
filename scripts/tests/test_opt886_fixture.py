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
