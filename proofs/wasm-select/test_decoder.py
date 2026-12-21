"""Parser refusals and typed stack controls without a compiler build."""

from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import decoder as d  # noqa: E402


class DecoderTests(unittest.TestCase):
    def test_roundtrip(self):
        tree = ("choose", "lt", ("arg", 0), ("lit", 12), ("arg", 0), ("arg", 1))
        self.assertEqual(d.expression(d.encode(tree)), tree)

    def test_refusals(self):
        for raw in (
            b"\x20\x80\x00",
            b"\x20\x02",
            b"\x42\x40",
            b"\x20\x00\x53",
            b"\x20\x00\x20\x01\x53\x04\x7e\x20\x00\x05\x20\x01",
            b"\x01",
        ):
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                d.expression(raw)
        for raw in (b"", b"\0asm\x01\0\0\0", b"not wasm"):
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                d.module(raw)


if __name__ == "__main__":
    unittest.main()
