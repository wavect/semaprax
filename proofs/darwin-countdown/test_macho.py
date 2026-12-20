import os
from pathlib import Path
import struct
import unittest

import macho


class InvalidInputs(unittest.TestCase):
    def test_refuse_non_macho_and_oversize(self):
        for raw in (
            b"",
            bytes(32),
            b"\xca\xfe\xba\xbe" + bytes(60),
            bytes((64 << 20) + 1),
        ):
            with self.subTest(length=len(raw)), self.assertRaises(ValueError):
                macho.parse(raw)

    def test_invalid_load_command(self):
        header = struct.pack("<8I", 0xFEEDFACF, 0x100000C, 0, 2, 1, 8, 0, 0)
        with self.assertRaises(ValueError):
            macho.parse(header + struct.pack("<II", 0x19, 8))


@unittest.skipUnless(
    os.environ.get("SPX_MACHO"), "set SPX_MACHO to a local linked countdown image"
)
class Fixture(unittest.TestCase):
    def setUp(self):
        self.raw = Path(os.environ["SPX_MACHO"]).read_bytes()

    def command(self, target):
        pos = 32
        ncmds = struct.unpack_from("<I", self.raw, 16)[0]
        for _ in range(ncmds):
            cmd, size = struct.unpack_from("<II", self.raw, pos)
            if cmd == target:
                return pos
            pos += size
        self.fail("missing load command")

    def test_real_image(self):
        image = macho.parse(self.raw)
        self.assertEqual(image.entry, image.symbols["_main"])
        self.assertIn("_printf", image.stubs)
        self.assertIn("_snprintf", image.stubs)
        self.assertIn("___stack_chk_guard", image.got)
        self.assertIsInstance(image.word(image.entry), int)
        with self.assertRaises(ValueError):
            image.word(0)
        with self.assertRaises(ValueError):
            image.read(0, 1)

    def test_wrong_entry(self):
        altered = bytearray(self.raw)
        offset = self.command(0x80000028)
        entry = struct.unpack_from("<Q", altered, offset + 8)[0]
        struct.pack_into("<Q", altered, offset + 8, entry + 4)
        with self.assertRaises(ValueError):
            macho.parse(bytes(altered))

    def test_malformed_section_mapping(self):
        altered = bytearray(self.raw)
        pos = 32
        while True:
            cmd, size = struct.unpack_from("<II", altered, pos)
            if cmd == 0x19 and altered[pos + 8 : pos + 24].rstrip(b"\0") == b"__TEXT":
                break
            pos += size
        section_offset = pos + 72
        offset = struct.unpack_from("<I", altered, section_offset + 48)[0]
        struct.pack_into("<I", altered, section_offset + 48, offset + 4)
        with self.assertRaises(ValueError):
            macho.parse(bytes(altered))
