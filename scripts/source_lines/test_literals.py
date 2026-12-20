import hashlib
import importlib.util
from pathlib import Path
import unittest

_spec = importlib.util.spec_from_file_location(
    "source_lines_literals", Path(__file__).with_name("literals.py")
)
literals = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(literals)


def frame(entries, source, body):
    return (
        literals._json(
            [
                "source-literals-v1",
                len(source),
                hashlib.sha256(source).hexdigest(),
                entries,
            ]
        )
        + b"\n"
        + body
    )


class LiteralTests(unittest.TestCase):
    def test_roundtrip_repeated_text(self):
        source = (
            (
                "  response.status = http_response.status; // café\r\n"
                "  response.message = http_response.message;\n"
            )
            * 50
            + "end"
        ).encode()
        packed = literals.pack(source)
        self.assertIsNotNone(packed)
        self.assertEqual(packed, literals.pack(source))
        self.assertEqual(literals.unpack(packed), source)
        self.assertLess(len(packed), len(source))

    def test_no_candidate_and_invalid_source(self):
        self.assertIsNone(literals.pack(b"a"))
        with self.assertRaises(UnicodeError):
            literals.pack(b"\xff")
        with self.assertRaises(ValueError):
            literals.pack(b"x" * (literals.MAX_SOURCE + 1))

    def test_invalid_packets(self):
        source = b"abcdefghabcdefgh"
        valid = frame([["`", "abcdefgh"]], source, b"``")
        bad = [
            b"",
            b"{}\n",
            b"\xff\n",
            b" " + valid,
            frame([["`", "abcdefgh"], ["`", "abcdefgh"]], source, b"``"),
            frame([["`", "abc`efgh"]], source, b"``"),
            frame([["x", "abcdefgh"]], source, b"xx"),
            frame([["`", "short"]], source, b"``"),
            frame([["`", "abcdefgh"]], source, b"```"),
            frame([["`", "abcdefgh"]], source, b"`"),
            frame([["`", "abcdefgh"]], source, b"\xff"),
            literals._json(["source-literals-v1", True, "0" * 64, [["`", "abcdefgh"]]])
            + b"\n`",
            b"x" * (literals.MAX_HEADER + 1) + b"\n",
            b"x" * (literals.MAX_PACKET + 1),
        ]
        for packet in bad:
            with self.subTest(packet=packet[:100]), self.assertRaises(ValueError):
                literals.unpack(packet)
        self.assertEqual(literals.unpack(valid), source)

    def test_different_line_endings_and_unicode(self):
        source = (
            ("alpha βeta 200 OK\r\n" * 20) + ("alpha βeta 200 OK\n" * 20) + "last"
        ).encode()
        encoded = literals.pack(source)
        self.assertIsNotNone(encoded)
        self.assertEqual(literals.unpack(encoded), source)


if __name__ == "__main__":
    unittest.main()
