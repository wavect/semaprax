"""Entry extraction controls. The changed words stay in the image reader."""

from dataclasses import replace
import os
from pathlib import Path
import unittest

import entry
import macho


@unittest.skipUnless(os.environ.get("SPX_MACHO"), "set SPX_MACHO to the down(3) binary")
class EntryTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.image = macho.parse(Path(os.environ["SPX_MACHO"]).read_bytes())

    def test_exact_main_and_argument(self):
        image = self.image
        doc, result = entry.document(image, 3)
        self.assertIn("theorem countdown", doc)
        self.assertEqual(result["continuation"], image.entry + 120)
        self.assertEqual(
            result["words"], [image.word(image.entry + i * 4) for i in range(30)]
        )
        self.assertEqual(result["helper"], image.symbols[entry.HELPER])
        self.assertEqual(result["guard_slot"], image.got["___stack_chk_guard"])
        for n in (False, 0, 1, 4, 65536):
            with self.subTest(n=n), self.assertRaises(ValueError):
                entry.document(image, n)

    def test_changed_word_at_every_position(self):
        image = self.image
        for i in range(30):
            pc = image.entry + 4 * i
            word = image.word(pc)
            start, _, offset = next(row for row in image._code if row[0] <= pc < row[1])
            raw = bytearray(image._raw)
            raw[offset + pc - start] ^= 0x20
            changed = replace(image, _raw=bytes(raw))
            self.assertEqual(changed.word(pc), word ^ 0x20)
            with self.subTest(i=i), self.assertRaisesRegex(ValueError, "entry words"):
                entry.document(changed, 3)

    def test_entry_range_symbol_guard_and_target(self):
        image = self.image
        for altered in (
            replace(image, entry=image.entry + 4),
            replace(image, text_end=image.entry + 116),
            replace(image, got={}),
            replace(
                image, got={"___stack_chk_guard": image.got["___stack_chk_guard"] + 8}
            ),
            replace(
                image,
                symbols={
                    **image.symbols,
                    entry.HELPER: image.symbols[entry.HELPER] + 4,
                },
            ),
        ):
            with self.assertRaises(ValueError):
                entry.document(altered, 3)
