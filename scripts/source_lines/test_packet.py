import hashlib
import importlib.util
from pathlib import Path
import unittest

_spec = importlib.util.spec_from_file_location(
    "source_lines_packet", Path(__file__).with_name("packet.py")
)
packet = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(packet)


class BytesCounter:
    def count(self, data, tokenizer):
        return len(data)


class TieCounter:
    def count(self, data, tokenizer):
        return 1


def frame(body, source=b""):
    return packet._encode(
        ["source-lines-v1", len(source), hashlib.sha256(source).hexdigest(), body]
    )


class PacketTests(unittest.TestCase):
    def test_roundtrip_and_compression(self):
        source = (
            b"".join(
                ('@id("pad.%d") fn pad%d() -> i64 { %d }\r\n' % (n, n, n)).encode()
                for n in range(32)
            )
            + "  # café".encode()
        )
        packed = packet.pack(source, BytesCounter(), "bytes")
        self.assertIn(b'"t"', packed)
        self.assertEqual(packet.unpack(packed), source)
        self.assertLess(len(packed), len(frame([["r", source.decode()]], source)))

    def test_fixed_digits_and_mixed_runs(self):
        source = (
            b"".join(
                ('@id("pad.%d") fn pad%d() -> i64 { %d } // 007\n' % (n, n, n)).encode()
                for n in range(32)
            )
            + b"control 3 8\ncontrol 4 9\n"
            + b"".join(
                ("func pad%d() -> int { %d }\n" % (n, n)).encode() for n in range(32)
            )
        )
        packed = packet.pack(source, BytesCounter(), "bytes")
        self.assertIn(b'"t"', packed)
        self.assertLess(len(packed), len(frame([["r", source.decode()]], source)))
        self.assertEqual(packet.unpack(packed), source)

    def test_fixed_digits_are_allowed_but_numeric_boundaries_are_not(self):
        source = b"x1 i64\nx2 i64\n"
        self.assertEqual(
            packet.unpack(frame([["t", ["x", " i64\n"], 1, 1, 2]], source)), source
        )
        for parts in (["x1", "\n"], ["x", "2\n"], ["x", "", "\n"]):
            with self.subTest(parts=parts), self.assertRaises(ValueError):
                packet.unpack(frame([["t", parts, 1, 1, 2]], source))

    def test_exact_and_tie(self):
        for source in (b"", b"one\r\ntwo\nthree\r", "π\u2028x".encode(), b"000 00\n"):
            packed = packet.pack(source, TieCounter(), "bytes")
            self.assertEqual(packed, frame([["r", source.decode()]], source))
            self.assertEqual(packet.unpack(packed), source)

    def test_invalid_packets(self):
        bad = [
            b"\xff",
            b"{}",
            b" [ ]",
            frame([["unknown"]]),
            frame([["t", ["", ""], True, 1, 2]]),
            frame([["t", ["", ""], 0, 1, packet.MAX_LINES + 1]]),
            frame([["t", ["", ""], 0, -1, 2]]),
            frame([["t", ["1", ""], 0, 1, 2]]),
            frame([["r", "x"]]),
            packet._encode(["source-lines-v1", True, "0" * 64, []]),
        ]
        for data in bad:
            with self.subTest(data=data), self.assertRaises(ValueError):
                packet.unpack(data)

    def test_invalid_source(self):
        with self.assertRaises(UnicodeError):
            packet.pack(b"\xff", BytesCounter(), "bytes")
        with self.assertRaises(ValueError):
            packet.pack(b"x" * (packet.MAX_SOURCE + 1), BytesCounter(), "bytes")


if __name__ == "__main__":
    unittest.main()
