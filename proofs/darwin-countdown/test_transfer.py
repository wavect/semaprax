"""Exact linked-word controls for the kernel-checked recursive transfer."""

import os
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts/graph_review"))
import macho
import transfer

LEAN = os.environ.get("LEAN")
IMAGE = os.environ.get("SPX_MACHO")


class OffsetOverride:
    def __init__(self, base, offset, word):
        self.read = base.read
        self.base, self.offset, self.replacement = base, offset, word
        self.symbols, self.text_start, self.text_end = (
            base.symbols,
            base.text_start,
            base.text_end,
        )

    def __getattr__(self, name):
        return getattr(self.base, name)

    def word(self, pc):
        return (
            self.replacement
            if pc == self.symbols[transfer.HELPER] + self.offset
            else self.base.word(pc)
        )


class Override:
    def __init__(self, base, index, word):
        self.read = base.read
        self.base, self.index, self.replacement = base, index, word
        self.symbols, self.text_start, self.text_end = (
            base.symbols,
            base.text_start,
            base.text_end,
        )

    def __getattr__(self, name):
        return getattr(self.base, name)

    def word(self, pc):
        offset = pc - self.symbols[transfer.HELPER] - transfer.START
        return self.replacement if offset == self.index * 4 else self.base.word(pc)


@unittest.skipUnless(LEAN and IMAGE, "set LEAN and SPX_MACHO")
class LinkedTransfer(unittest.TestCase):
    def test_exact_words_and_mutations(self):
        image = macho.parse(Path(IMAGE).read_bytes())
        with tempfile.TemporaryDirectory() as root:
            work = Path(root)
            result = transfer.check(image, Path(LEAN), work)
            self.assertEqual(len(result["words"]), 10)
            for index, replacement in [
                (5, 0xD1000821),
                (9, 0x94000001),
                (3, 0xB50006A1),
            ]:
                with self.subTest(index=index), self.assertRaises(ValueError):
                    transfer.check(
                        Override(image, index, replacement), Path(LEAN), work
                    )

    def test_linked_return_mutations(self):
        image = macho.parse(Path(IMAGE).read_bytes())
        with tempfile.TemporaryDirectory() as root:
            for offset, original, changed in [
                (0x19C, 0x51000508, 0x51000908),  # depth minus two
                (0x1A4, 0x35FFF700, 0x34FFF700),  # reverse status test
                (0x80, 0xF9000275, 0xF9000276),  # publish another register
                (0xE4, 0xB4000655, 0xB5000655),  # reverse result test
            ]:
                with self.subTest(offset=offset):
                    self.assertEqual(
                        image.word(image.symbols[transfer.HELPER] + offset), original
                    )
                    modified = Override(image, (offset - transfer.START) // 4, changed)
                    with self.assertRaisesRegex(
                        ValueError, "linked Lean proof refused"
                    ):
                        transfer.check(modified, Path(LEAN), Path(root))

    def test_linked_entry_and_epilogue_mutations(self):
        image = macho.parse(Path(IMAGE).read_bytes())
        with tempfile.TemporaryDirectory() as root:
            for offset, original, changed in [
                (0x00, 0xA9BC6FFC, 0xA9BD6FFC),
                (0x34, 0x7104011F, 0x71000D1F),
                (0x38, 0x540003E3, 0x540003E2),
                (0x94, 0xEB08013F, 0xEB09013F),
                (0x98, 0x54000921, 0x54000920),
                (0x9C, 0x911083FF, 0x911043FF),
                (0xA4, 0xA9424FF4, 0xA9414FF4),
                (0xB0, 0xD65F03C0, 0xD65F0200),
            ]:
                with self.subTest(offset=offset):
                    self.assertEqual(
                        image.word(image.symbols[transfer.HELPER] + offset), original
                    )
                    with self.assertRaisesRegex(
                        ValueError, "linked Lean proof refused"
                    ):
                        transfer.check(
                            OffsetOverride(image, offset, changed),
                            Path(LEAN),
                            Path(root),
                        )

    def test_status_construction_and_branch_mutations(self):
        image = macho.parse(Path(IMAGE).read_bytes())
        with tempfile.TemporaryDirectory() as root:
            for offset, old, new in [
                (0x64, 0x910053E2, 0x910063E2),
                (0x6C, 0x940000AF, 0x940000AE),
                (0x7C, 0x35000040, 0x34000040),
            ]:
                with self.subTest(offset=offset):
                    self.assertEqual(
                        image.word(image.symbols[transfer.HELPER] + offset), old
                    )
                    with self.assertRaisesRegex(
                        ValueError, "linked Lean proof refused"
                    ):
                        transfer.check(
                            OffsetOverride(image, offset, new), Path(LEAN), Path(root)
                        )
        bad = OffsetOverride(image, 0, image.word(image.symbols[transfer.HELPER]))
        bad.read = lambda addr, length: bytes(length)
        with self.assertRaisesRegex(ValueError, "linked status string drift"):
            transfer.document(bad)

    def test_truncated_block_refused(self):
        image = macho.parse(Path(IMAGE).read_bytes())
        broken = Override(image, 0, 0)
        broken.text_end = image.symbols[transfer.HELPER] + transfer.START + 36
        with self.assertRaises(ValueError):
            transfer.document(broken)
