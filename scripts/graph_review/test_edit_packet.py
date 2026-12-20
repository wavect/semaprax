import itertools
import json
import unittest

import edit_packet as packet


class Packets(unittest.TestCase):
    def test_round_trip(self):
        values = [
            b"",
            b"same",
            b"x",
            b"xyz",
            b"xxx",
            b"xyx",
            b"\r\n",
            b"\n",
            b"\x00",
            "🦦xé".encode(),
            "🦦xe\u0301".encode(),
        ]
        for a, b in itertools.product(values, repeat=2):
            self.assertEqual(packet.restore(a, packet.pack(a, b)), b)

    def test_tampering(self):
        wire = packet.pack(b"aaa", b"aba")
        with self.assertRaises(ValueError):
            packet.restore(b"aab", wire)
        for start, end, text in [
            (0, 3, "aba"),
            (-1, 1, ""),
            (2, 1, ""),
            (True, 2, "b"),
            (1, 2, 1),
            (0, 4, ""),
            (1, 2, "\ud800"),
        ]:
            data = (
                json.dumps(
                    [*json.loads(wire)[:2], start, end, text], separators=(",", ":")
                ).encode()
                + b"\n"
            )
            with self.assertRaises(ValueError):
                packet.restore(b"aaa", data)
        for bad in [wire + b"\n", b"{}", b"[", b"\xff", b"x" * (packet.LIMIT + 1)]:
            with self.assertRaises(ValueError):
                packet.restore(b"aaa", bad)

    def test_bounds(self):
        with self.assertRaises(ValueError):
            packet.pack(b"", b"a" * (packet.review.MAX_SOURCE + 1))
        with self.assertRaises(ValueError):
            packet.pack(b"\xff", b"")
