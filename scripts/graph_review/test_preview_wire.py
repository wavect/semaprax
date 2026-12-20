import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import preview_wire as wire
import review

VERA = Path(__file__).resolve().parents[2] / "benchmarks/cross-language-v1/vera"


class Transport(unittest.TestCase):
    def setUp(self):
        self.items = json.loads((VERA / "edit-local.json").read_bytes())["edits"]

    def test_roundtrip(self):
        for case, row in self.items.items():
            raw = review.encode(row["semaprax"])
            packed = wire.pack(raw)
            self.assertLess(len(packed), len(raw), case)
            self.assertEqual(wire.unpack(packed), raw, case)
            self.assertEqual(wire.pack(wire.unpack(packed)), packed)

    def test_reject_ambiguous_or_damaged_input(self):
        value = self.items["break"]["semaprax"]
        raw = review.encode(value)
        for bad in [
            raw.replace(b"{", b'{"status":"clear",', 1),
            raw + b" ",
            raw[:-1],
            b"\xff",
            raw.replace(b'"lost":1', b'"lost":0'),
            raw.replace(b'"status":"refuted"', b'"status":"clear"'),
            review.encode(dict(value, authority="none")),
        ]:
            with self.assertRaises(ValueError):
                wire.pack(bad)
        valid = json.loads(wire.pack(raw))
        for position, wrong in [
            (0, "p2"),
            (1, "clear"),
            (2, "xppc"),
            (3, True),
            (4, "A" * 42 + "B"),
            (5, [["lost", "f", "body", None, None]]),
        ]:
            broken = valid.copy()
            broken[position] = wrong
            with self.assertRaises(ValueError):
                wire.unpack(review.encode(broken))
        with self.assertRaises(ValueError):
            wire.unpack(review.encode(valid + [[]]))

    def test_incomplete_and_unchecked(self):
        value = self.items["unchanged"]["semaprax"]
        for item in [
            dict(
                value,
                status="review",
                contracts="inconclusive",
                incomplete=["module_metadata_changed"],
            ),
            dict(
                value,
                status="review",
                contracts="inconclusive",
                findings=[["p", [], ["unsupported"]]],
            ),
            dict(value, profile="templates", status="review", contracts="unchecked"),
        ]:
            raw = review.encode(item)
            self.assertEqual(wire.unpack(wire.pack(raw)), raw)

    def test_atomic_budget_and_cli(self):
        def run(action, data, limit):
            return subprocess.run(
                [
                    sys.executable,
                    "-I",
                    "-B",
                    wire.__file__,
                    action,
                    "--max-bytes",
                    str(limit),
                ],
                input=data,
                capture_output=True,
                timeout=10,
            )

        raw = review.encode(self.items["weaken"]["semaprax"])
        encoded = wire.pack(raw)
        for action, value, expected in [
            ("pack", raw, encoded),
            ("unpack", encoded, raw),
        ]:
            good = run(action, value, len(expected))
            self.assertEqual((good.returncode, good.stdout), (0, expected))
            limited = run(action, value, len(expected) - 1)
            self.assertEqual((limited.returncode, limited.stdout), (2, b""))

    @unittest.skipUnless(os.getenv("SPX"), "set SPX")
    def test_live_nonbody_profiles(self):
        with tempfile.TemporaryDirectory() as name:
            saved = tempfile.tempdir
            try:
                tempfile.tempdir = name
                for profile, folder, a, b in [
                    ("induction", "recursion", "good", "bad_base"),
                    ("templates", "calls", "generic_good", "generic_bad"),
                    ("calls", "calls", "generic_good", "generic_bad"),
                ]:
                    root = VERA / folder
                    report = wire.preview_edit.generate(
                        Path(os.environ["SPX"]),
                        root / (a + ".spx"),
                        root / (b + ".spx"),
                        profile,
                    )
                    raw = wire.preview_edit.render(
                        report, True, review.MAX_REPORT, None
                    )
                    self.assertEqual(wire.unpack(wire.pack(raw)), raw, profile)
            finally:
                tempfile.tempdir = saved
