"""Canonical multi-edit packet controls."""

import json
import unittest
import edit_packet
import multi_edit
import review


class MultiEditTests(unittest.TestCase):
    def test_roundtrip_and_single_compatibility(self):
        before = ("α" + "x" * 200 + "β").encode()
        after = ("γ" + "x" * 200 + "δ").encode()
        wire = multi_edit.pack(before, after)
        self.assertEqual(json.loads(wire)[0], multi_edit.SCHEMA)
        self.assertEqual(multi_edit.restore(before, wire), after)
        self.assertEqual(
            multi_edit.restore(before, edit_packet.pack(before, after)), after
        )
        with self.assertRaises(ValueError):
            multi_edit.restore(before + b"x", wire)

    def test_insertions_and_deletions_across_lines(self):
        before = ("é\n" + "x" * 512 + "\nαbc").encode()
        after = ("é!\n" + "x" * 512 + "\nα").encode()
        for a, b in [(before, after), (after, before)]:
            wire = multi_edit.pack(a, b)
            self.assertEqual(json.loads(wire)[0], multi_edit.SCHEMA)
            self.assertEqual(multi_edit.restore(a, wire), b)

    def test_noncanonical_and_overlap_refused(self):
        before = b"a" * 200
        after = b"b" + b"a" * 198 + b"b"
        row = json.loads(multi_edit.pack(before, after))
        row[2].append([0, 1, "b"])
        with self.assertRaises(ValueError):
            multi_edit.restore(before, review.encode(row))
        with self.assertRaises(ValueError):
            multi_edit.restore(before, multi_edit.pack(before, after) + b" ")

    def test_fallback_for_insert_and_many_edits(self):
        for before, after in [
            (b"", b""),
            (b"abc", b"abc"),
            (b"abc", b"abxc"),
            (b"ab" * 200, b"cb" * 200),
        ]:
            self.assertEqual(
                multi_edit.pack(before, after), edit_packet.pack(before, after)
            )
