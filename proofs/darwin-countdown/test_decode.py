import unittest

from decode import decode


class DecoderTests(unittest.TestCase):
    def test_linked_instruction_words(self):
        rows = [
            (0x4B0, 0xA9BD57F6, ("stp", 64, 22, 21, 31, -48, 2)),
            (0x824, 0xA8C46FFC, ("ldp", 64, 28, 27, 31, 64, 1)),
            (0x4D4, 0x6F00E400, ("movi_zero", 0)),
            (0x4D8, 0xAD0103E0, ("stp", 128, 0, 0, 31, 32, 0)),
            (0x4E0, 0x3D801BE0, ("str", 128, 0, 31, 96)),
            (0x4E8, 0x528B0868, ("movz", 32, 8, 0x5843, 0)),
            (0x4EC, 0x72AA6A08, ("movk", 32, 8, 0x5350, 16)),
            (0x4F8, 0x4E080D01, ("dup_2d", 1, 8)),
            (0x4FC, 0x3C8283E1, ("str", 128, 1, 31, 40)),
            (0x4D0, 0xF81D83A8, ("str", 64, 8, 29, -40)),
            (0x7D0, 0x3DC39900, ("ldr", 128, 0, 8, 0xE60)),
            (0x790, 0xAA0203F3, ("mov", 64, 19, 2)),
            (0x7AC, 0x7104011F, ("subs", 32, 31, 8, 256)),
            (0x80C, 0xEB08013F, ("cmp_reg", 64, 9, 8)),
            (0x834, 0xB7F80401, ("tbnz", 1, 63, 0x1000008B4)),
            (0x7E8, 0x36000A80, ("tbz", 0, 0, 0x100000938)),
            (0x810, 0x54000921, ("b.cond", 1, 0x100000934)),
            (0x7B0, 0x540003E3, ("b.cond", 3, 0x10000082C)),
            (0x850, 0x97FFFFCA, ("bl", 0x100000778)),
            (0x590, 0x9BAA2134, ("umaddl", 20, 9, 10, 8)),
            (0x594, 0x39550288, ("ldr", 8, 8, 20, 0x540)),
            (0x918, 0xB9005288, ("str", 32, 8, 20, 80)),
            (0x4C4, 0x90000028, ("adrp", 8, 0x100004000)),
            (0x828, 0xD65F03C0, ("ret", 30)),
        ]
        for offset, word, result in rows:
            with self.subTest(offset=hex(offset)):
                self.assertEqual(decode(0x100000000 + offset, word), result)

    def test_invalid_encodings(self):
        for pc, word in [
            (0, 0),
            (1, 0xD65F03C0),
            (0, -1),
            (0, 1 << 32),
            (0, 0xD503201F),
            (0, 0x52C00000),
        ]:
            with self.subTest(pc=pc, word=word), self.assertRaises(ValueError):
                decode(pc, word)
