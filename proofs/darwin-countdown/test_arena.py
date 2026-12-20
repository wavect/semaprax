"""Word and import mutations of the reached depth-status path."""

import os
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts/graph_review"))
import arena
import macho
import transfer

IMAGE = os.environ.get("SPX_MACHO")
LEAN = os.environ.get("LEAN")


class Changed:
    def __init__(self, base, address, word):
        self.base, self.address, self.replacement = base, address, word

    def __getattr__(self, name):
        return getattr(self.base, name)

    def word(self, pc):
        return self.replacement if pc == self.address else self.base.word(pc)


@unittest.skipUnless(IMAGE, "set SPX_MACHO")
class ArenaBinding(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.image = macho.parse(Path(IMAGE).read_bytes())
        cls.push = cls.image.symbols[arena.PUSH]
        cls.utf8 = cls.image.symbols[arena.UTF8]

    def test_reached_blocks(self):
        suffix, report = arena.document(self.image)
        self.assertIn("theorem committed", suffix)
        self.assertEqual(len(report["push_words"]), 85)
        self.assertEqual(len(report["ascii_words"]), 12)
        self.assertEqual(report["domain"], "semaprax.runtime.v1")
        self.assertEqual(report["imports"].keys(), {"_strcmp", "_memcpy", "_bzero"})

    def test_reject_retargeted_branches_and_store(self):
        for address, reason in (
            (self.push + 0x44, "arena call target"),
            (self.push + 0xC0, "arena call target"),
            (self.push + 0x124, "arena call target"),
            (self.push + 0x13C, "arena call target"),
            (self.push + 0xD0, "guard or publication"),
            (self.push + 0x144, "guard or publication"),
            (self.push + 0x14C, "guard or publication"),
            (self.utf8 + 0x20, "guard or publication"),
            (self.image.stubs["_memcpy"] + 8, "bad import stub"),
        ):
            with (
                self.subTest(address=hex(address)),
                self.assertRaisesRegex(ValueError, reason),
            ):
                arena.document(
                    Changed(self.image, address, self.image.word(address) ^ 1)
                )

    @unittest.skipUnless(LEAN, "set LEAN")
    def test_increment_change_reaches_lean_and_fails(self):
        address = self.push + 0x104
        self.assertEqual(self.image.word(address), 0x11000538)
        changed = Changed(self.image, address, 0x11000938)
        _, report = arena.document(changed)
        self.assertEqual(report["push_words"][0x104 // 4], 0x11000938)
        with (
            tempfile.TemporaryDirectory() as work,
            self.assertRaisesRegex(ValueError, "linked Lean proof refused"),
        ):
            transfer.check(changed, Path(LEAN), Path(work))
