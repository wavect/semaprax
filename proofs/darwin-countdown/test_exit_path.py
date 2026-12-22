"""Linked continuation controls. Overrides only affect the local reader."""

from dataclasses import replace
import os
from pathlib import Path
import unittest

import exit_path
import macho


@unittest.skipUnless(os.environ.get("SPX_MACHO"), "set SPX_MACHO to a countdown binary")
class ExitTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.image = macho.parse(Path(os.environ["SPX_MACHO"]).read_bytes())

    def test_exact_continuations(self):
        image = self.image
        doc, result = exit_path.document(image)
        self.assertIn("theorem success", doc)
        self.assertIn("theorem failure", doc)
        words = dict(result["words"])
        self.assertEqual(len(words), 60)
        self.assertEqual(words[0x188], 0xD65F03C0)
        self.assertEqual(
            result["imports"],
            {name: image.stubs[name] for name in exit_path.CALLS.values()},
        )
        self.assertEqual(result["guard_slot"], image.got["___stack_chk_guard"])
        self.assertEqual(result["stderr_slot"], image.got["___stderrp"])

    def test_each_exit_word_is_bound(self):
        image = self.image
        _, result = exit_path.document(image)
        for offset, word in result["words"]:
            pc = image.entry + offset
            start, _, raw_offset = next(
                row for row in image._code if row[0] <= pc < row[1]
            )
            raw = bytearray(image._raw)
            raw[raw_offset + pc - start] ^= 0x20
            changed = replace(image, _raw=bytes(raw))
            self.assertEqual(changed.word(pc), word ^ 0x20)
            with (
                self.subTest(offset=offset),
                self.assertRaisesRegex(ValueError, "exit instruction drift"),
            ):
                exit_path.document(changed)

    def test_formatted_strings_and_domain_bound(self):
        image = self.image
        page = (image.entry + 0x198) & ~4095
        for offset in (0xE90, 0xEF3, 0x1139):
            address = page + offset
            start, _, raw_offset = next(
                row for row in image._readable if row[0] <= address < row[1]
            )
            raw = bytearray(image._raw)
            raw[raw_offset + address - start] ^= 1
            with (
                self.subTest(offset=offset),
                self.assertRaisesRegex(ValueError, "exit string drift"),
            ):
                exit_path.document(replace(image, _raw=bytes(raw)))

    def test_imports_and_load_targets(self):
        image = self.image
        for name in exit_path.CALLS.values():
            altered = replace(
                image, stubs={k: v for k, v in image.stubs.items() if k != name}
            )
            with (
                self.subTest(name=name),
                self.assertRaisesRegex(ValueError, "missing import"),
            ):
                exit_path.document(altered)
        for name in ("___stack_chk_guard", "___stderrp"):
            altered = replace(image, got={**image.got, name: image.got[name] + 8})
            with (
                self.subTest(name=name),
                self.assertRaisesRegex(ValueError, "exit data import drift"),
            ):
                exit_path.document(altered)
