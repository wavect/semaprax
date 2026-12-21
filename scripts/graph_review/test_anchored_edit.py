"""Sparse packet bounds, deterministic alignment and prior wire compatibility."""

import json
import random
import unittest

import edit_packet
import multi_edit as multi
import review


class Anchored(unittest.TestCase):
    def compare(self, before, after):
        wire = multi.pack(before, after, anchored=True)
        self.assertEqual(multi.restore(before, wire), after)
        old = multi.pack(before, after)
        self.assertEqual(multi.restore(before, old), after)
        self.assertLessEqual(len(wire), len(old))
        self.assertEqual(wire, multi.pack(before, after, anchored=True))
        return json.loads(wire)

    def test_unicode_unaligned_and_reverse(self):
        middle = ("same\n" * 100 + "only anchor💡\n" + "repeat\n" * 100).encode()
        before = "é1\n".encode() + middle + b"end"
        after = "é2\ninsert\n".encode() + middle + b"new"
        for a, b in ((before, after), (after, before)):
            row = self.compare(a, b)
            self.assertEqual(row[0], multi.ANCHORED)
            self.assertEqual(row[2][0][0], 1)
            self.assertEqual(len(row[2]), 2)
            self.assertLess(len(review.encode(row)), 150)
            self.assertEqual(json.loads(multi.pack(a, b))[0], edit_packet.SCHEMA)
            for bad in (
                row[2][::-1],
                row[2] + [row[2][-1]],
                [[False, 0, "x"]],
                [[0, 0, "x"]],
            ):
                with self.assertRaises(ValueError):
                    multi.restore(a, review.encode([*row[:2], bad]))
            with self.assertRaises(ValueError):
                multi.restore(a + b"!", review.encode(row))
            with self.assertRaises(ValueError):
                multi.restore(a, review.encode(row) + b" ")

    def test_unprofitable_and_bounded_fallback(self):
        for before, after in [
            (b"", b""),
            (b"foo", b"foo\n"),
            (b"\n" * 300, b"a\n" * 300),
            (b"x\n" * multi.MAX_LINES + b"end", b"y\n" + b"x\n" * multi.MAX_LINES),
        ]:
            self.assertEqual(
                multi.pack(before, after, anchored=True), multi.pack(before, after)
            )
        middle = (
            b"a\n" * (multi.MAX_LINES // 2)
            + b"unique\n"
            + b"b\n" * (multi.MAX_LINES // 2)
        )
        self.assertEqual(
            self.compare(b"a\n" + middle + b"end", b"add\nb\n" + middle + b"last")[0],
            edit_packet.SCHEMA,
        )
        many = b"".join((str(i) + " padding" * 8 + "\n").encode() for i in range(140))
        after = b"new\n" + many.replace(b"\n", b"\nextra\n")
        self.assertEqual(self.compare(many, after)[0], edit_packet.SCHEMA)
        with self.assertRaises(ValueError):
            multi.pack(b"", b"x" * (review.MAX_SOURCE + 1), anchored=True)

    def test_reordering_and_repeated_lines(self):
        rng = random.Random(2793)
        lines = ["a\n", "b\r\n", "α\u2028β\n", "\n", "}\n", "x" * 50 + "\n", "💡\n"]
        for _ in range(120):
            a = [rng.choice(lines + [str(i) + "\n"]) for i in range(40)]
            b = a.copy()
            for _ in range(10):
                index = rng.randrange(len(b))
                b[index : index + rng.randrange(3)] = [rng.choice(lines)]
            if rng.randrange(2):
                b.reverse()
            self.compare("".join(a).encode(), "".join(b).encode())
