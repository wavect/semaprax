import hashlib
import io
import unittest

import complete_listings as listing


class CompleteListingTests(unittest.TestCase):
    def test_literal_words_are_bound_but_not_instructions(self):
        raw = b"000000010033b0a8\t.long\t0x53414847\n000000010033b0ac\tret\n"
        report = listing.scan(io.BytesIO(raw), "otool")
        self.assertEqual((report["instructions"], report["literal_words"]), (1, 1))
        self.assertEqual(report["sha256"], "sha256:" + hashlib.sha256(raw).hexdigest())
        with self.assertRaises(ValueError):
            listing.scan(io.BytesIO(raw.replace(b"0x53414847", b"garbage")), "otool")

    def test_scans_past_old_prefix_and_ignores_symbols_and_comments(self):
        data = (
            b"binary: file format elf64-x86-64\n0000000000000000 <call_idiv>:\n"
            + b"   0: 90                    nop # call idiv\n" * 4000
            + b"  10: e8 00 00 00 00        callq 15 <imul>\n"
            + b"  15: 48 f7 f9              idivq %rcx # mul\n"
        )
        self.assertGreater(len(data), 128 * 1024)
        report = listing.scan(io.BytesIO(data), "objdump")
        self.assertEqual(report["bytes"], len(data))
        self.assertEqual(report["sha256"], "sha256:" + hashlib.sha256(data).hexdigest())
        self.assertEqual(report["instructions"], 4002)
        self.assertEqual(report["mnemonics"]["callq"], 1)
        self.assertEqual(report["mnemonics"]["idivq"], 1)
        self.assertEqual(report["mnemonics"]["imul"], 0)
        self.assertEqual(report["mnemonics"]["mul"], 0)

    def test_otool_and_instruction_bytes(self):
        data = (
            b"_call:\n0000000100001234\tbl\t_target ; sdiv\n"
            b"0000000100001238  00 08 c1 9a  udiv x0, x0, x1\n"
            b"000000010000123c  d65f03c0  ret\n"
        )
        report = listing.scan(io.BytesIO(data), "otool")
        self.assertEqual(report["instructions"], 3)
        self.assertEqual(report["mnemonics"]["bl"], 1)
        self.assertEqual(report["mnemonics"]["udiv"], 1)
        self.assertEqual(report["mnemonics"]["sdiv"], 0)

    def test_rejects_malformed_and_truncated(self):
        for data, style in (
            (b"", "objdump"),
            (b"0: zz nope\n", "objdump"),
            (b"0: 90 nop", "objdump"),
            (b"0: 90 nop\x00\n", "objdump"),
            (b"0: 90 nop\n" + b"x" * (listing.MAX_LINE + 1), "objdump"),
            (b"0000000100001234 ???\n", "otool"),
        ):
            with self.subTest(data=data[:30]), self.assertRaises(ValueError):
                listing.scan(io.BytesIO(data), style)
        with self.assertRaises(ValueError):
            listing.scan(io.BytesIO(b"0: 90 nop\n"), "unknown")


if __name__ == "__main__":
    unittest.main()
