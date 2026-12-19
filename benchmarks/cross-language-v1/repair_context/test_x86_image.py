import struct
import unittest

from common import CheckedFailure
from x86_grammar import encode
from x86_image import BASE, ENTRY, SUFFIX, link, validate


class ImageTests(unittest.TestCase):
    def test_header_and_full_roundtrip(self):
        code = encode(b"72-")
        image = link(code)
        self.assertEqual(len(image), 120 + len(code) + len(SUFFIX))
        self.assertEqual(image[:16], b"\x7fELF\x02\x01\x01" + b"\0" * 9)
        self.assertEqual(
            struct.unpack_from("<HHIQQQIHHHHHH", image, 16),
            (2, 62, 1, ENTRY, 64, 0, 0, 64, 56, 1, 0, 0, 0),
        )
        self.assertEqual(
            struct.unpack_from("<IIQQQQQQ", image, 64),
            (1, 5, 0, BASE, BASE, len(image), len(image), 4096),
        )
        self.assertEqual(image[120:], code + SUFFIX)
        validate(b"72-", image)

    def test_reject_all_drift(self):
        image = link(encode(b"72-"))
        for offset in range(len(image)):
            mutated = image[:offset] + bytes([image[offset] ^ 1]) + image[offset + 1 :]
            with self.subTest(offset=offset), self.assertRaises(CheckedFailure):
                validate(b"72-", mutated)
        for altered in (image[:-1], image + b"\0", b"", None):
            with self.assertRaises(CheckedFailure):
                validate(b"72-", altered)
        with self.assertRaises(CheckedFailure):
            validate(b"27-", image)
        with self.assertRaises(CheckedFailure):
            validate(b"1+", image)
        with self.assertRaises(CheckedFailure):
            link(b"\x90" * 218)


if __name__ == "__main__":
    unittest.main()
