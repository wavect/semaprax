import struct
import unittest

from common import CheckedFailure
from native_elf import inspect_elf


def fixture():
    data = bytearray(4096)
    base = 0x400000
    ident = b"\x7fELF\x02\x01\x01" + b"\0" * 9
    struct.pack_into(
        "<16sHHIQQQIHHHHHH", data, 0, ident, 3, 62, 1, 0, 64, 0xB00, 0, 64, 56, 3, 64, 9, 8
    )
    for i, ph in enumerate(
        [
            (1, 5, 0, base, base, 0x400, 0x400, 0x1000),
            (1, 4, 0x400, base + 0x400, base + 0x400, 0x600, 0x600, 0x1000),
            (1, 6, 0xA00, base + 0x1A00, base + 0x1A00, 0x100, 0x200, 0x1000),
        ]
    ):
        struct.pack_into("<IIQQQQQQ", data, 64 + i * 56, *ph)
    data[0x200:0x204] = b"\x31\xc0\xc3\x90"
    target = base + 0x1A20
    data[0x310:0x312] = b"\xff\x25"
    struct.pack_into("<i", data, 0x312, target - (base + 0x310 + 6))
    data[0x400:0x405] = b"%ld\n\0"
    data[0x500:0x508] = b"\0printf\0"
    struct.pack_into("<IBBHQQ", data, 0x538, 1, 0x12, 0, 0, 0, 0)
    struct.pack_into("<QQq", data, 0x600, target, (1 << 32) | 7, 0)
    data[0x700:0x706] = b"\0main\0"
    struct.pack_into("<IBBHQQ", data, 0x738, 1, 0x12, 0, 1, base + 0x200, 4)
    names = b"\0.text\0.plt\0.dynstr\0.dynsym\0.rela.plt\0.strtab\0.symtab\0.shstrtab\0"
    data[0x800 : 0x800 + len(names)] = names

    def name(s):
        return names.index(s.encode())

    rows = [
        (0, 0, 0, 0, 0, 0, 0, 0, 0, 0),
        (name(".text"), 1, 6, base + 0x200, 0x200, 4, 0, 0, 16, 0),
        (name(".plt"), 1, 6, base + 0x300, 0x300, 32, 0, 0, 16, 16),
        (name(".dynstr"), 3, 2, base + 0x500, 0x500, 8, 0, 0, 1, 0),
        (name(".dynsym"), 11, 2, base + 0x520, 0x520, 48, 3, 1, 8, 24),
        (name(".rela.plt"), 4, 2, base + 0x600, 0x600, 24, 4, 0, 8, 24),
        (name(".strtab"), 3, 0, 0, 0x700, 6, 0, 0, 1, 0),
        (name(".symtab"), 2, 0, 0, 0x720, 48, 6, 1, 8, 24),
        (name(".shstrtab"), 3, 0, 0, 0x800, len(names), 0, 0, 1, 0),
    ]
    for i, section in enumerate(rows):
        struct.pack_into("<IIQQQQIIQQ", data, 0xB00 + i * 64, *section)
    return bytes(data)


class NativeELFTests(unittest.TestCase):
    def test_valid(self):
        result = inspect_elf(fixture())
        self.assertEqual(result["main"], (0x400200, b"\x31\xc0\xc3\x90"))
        self.assertEqual(result["printf"], 0x400310)
        self.assertEqual((result["format"], result["format_bytes"]), (0x400400, b"%ld\n\0"))

    def test_reject_drift(self):
        original = fixture()
        for offset in (0, 18, 0x310, 0x400, 0x600, 0x738 + 4):
            altered = bytearray(original)
            altered[offset] ^= 0x80
            with self.subTest(offset=offset), self.assertRaises(CheckedFailure):
                inspect_elf(bytes(altered))
        for altered in (b"", original[:100], original[:0xB00]):
            with self.assertRaises(CheckedFailure):
                inspect_elf(altered)


if __name__ == "__main__":
    unittest.main()
