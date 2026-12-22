import importlib.util
from pathlib import Path
import unittest

_spec = importlib.util.spec_from_file_location(
    "lsp_positions", Path(__file__).with_name("positions.py")
)
positions = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(positions)


def pos(line, character):
    return {"line": line, "character": character}


def span(start, end):
    return {"start": start, "end": end}


class PositionsTests(unittest.TestCase):
    def test_roundtrip_boundaries(self):
        source = "A😀e\u0301\r\n\rB\n".encode()
        for encoding in ("utf-8", "utf-16", "utf-32"):
            index = positions.Index(source, encoding)
            valid = [0, 1, 5, 6, 8, 10, 11, 12, 13]
            for offset in valid:
                self.assertEqual(index.offset(index.position(offset)), offset)
            for offset in (2, 3, 4, 7, 9):
                with (
                    self.subTest(encoding=encoding, offset=offset),
                    self.assertRaises(ValueError),
                ):
                    index.position(offset)
        index = positions.Index(source)
        self.assertEqual(index.offset(pos(0, 3)), 5)
        with self.assertRaises(ValueError):
            index.offset(pos(0, 2))
        self.assertEqual(index.position(len(source)), pos(3, 0))

    def test_differential_sparse_unicode_and_mixed_endings(self):
        source = ("a" * 1024 + "😀bø\r\n\rcé\n" + "z" * 1024 + "𐀀").encode()
        for encoding in ("utf-8", "utf-16", "utf-32"):
            index = positions.Index(source, encoding)
            # Independently enumerate every legal position and byte boundary.
            expected = {}
            byte = line = column = 0
            text = source.decode("utf-8")
            i = 0
            while i < len(text):
                expected[byte] = pos(line, column)
                char = text[i]
                if char in "\r\n":
                    if char == "\r" and i + 1 < len(text) and text[i + 1] == "\n":
                        byte += 1
                        i += 1
                    byte += 1
                    line += 1
                    column = 0
                else:
                    width = len(char.encode("utf-8"))
                    byte += width
                    column += (
                        width
                        if encoding == "utf-8"
                        else 1
                        if encoding == "utf-32"
                        else 1 + (ord(char) > 0xFFFF)
                    )
                i += 1
            expected[byte] = pos(line, column)
            for offset in range(len(source) + 1):
                if offset in expected:
                    self.assertEqual(index.position(offset), expected[offset])
                    self.assertEqual(index.offset(expected[offset]), offset)
                else:
                    with self.assertRaises(ValueError):
                        index.position(offset)
            for line_number in range(line + 1):
                legal = {
                    p["character"]
                    for p in expected.values()
                    if p["line"] == line_number
                }
                for character in range(max(legal) + 2):
                    if character not in legal:
                        with self.assertRaises(ValueError):
                            index.offset(pos(line_number, character))
            with self.assertRaises(ValueError):
                index.offset(pos(0, 10**100))
            with self.assertRaises(ValueError):
                index.offset(pos(10**100, 0))

    def test_many_empty_lines(self):
        index = positions.Index(b"\n" * 4096 + "😀".encode())
        self.assertEqual(index.position(4096), pos(4096, 0))
        self.assertEqual(index.offset(pos(4096, 2)), 4100)
        for encoding, width in (("utf-8", 4), ("utf-16", 2), ("utf-32", 1)):
            index = positions.Index("😀\n".encode() * 4096, encoding)
            self.assertEqual(index.offset(pos(4095, width)), 4095 * 5 + 4)
            self.assertEqual(index.position(4095 * 5 + 4), pos(4095, width))
            if width > 1:
                with self.assertRaises(ValueError):
                    index.offset(pos(4095, 1))

    def test_bad_positions(self):
        index = positions.Index(b"a\r\nb")
        for value in (
            pos(True, 0),
            pos(0, False),
            pos(-1, 0),
            pos(0, 2),
            pos(2, 0),
            {"line": 0},
            {"line": 0, "character": 0, "extra": 1},
        ):
            with self.subTest(value=value), self.assertRaises(ValueError):
                index.offset(value)
        for value in (-1, 5, True, 2):
            with self.subTest(value=value), self.assertRaises(ValueError):
                index.position(value)
        with self.assertRaises(ValueError):
            index.range(3, 0)
        with self.assertRaises(ValueError):
            positions.Index(b"\xff")
        with self.assertRaises(ValueError):
            positions.Index(b"", "utf-7")

    def test_sequential_changes_and_range_length(self):
        source = "a😀\r\nb".encode()
        edits = [
            {"range": span(pos(0, 1), pos(1, 0)), "rangeLength": 4, "text": "X\n"},
            {"range": span(pos(1, 0), pos(1, 1)), "rangeLength": 1, "text": "c"},
        ]
        self.assertEqual(positions.changes(source, edits), b"aX\nc")
        self.assertEqual(source, "a😀\r\nb".encode())
        utf8 = [{"range": span(pos(0, 1), pos(0, 5)), "rangeLength": 4, "text": "x"}]
        self.assertEqual(positions.changes(source, utf8, "utf-8"), b"ax\r\nb")
        utf32 = [{"range": span(pos(0, 1), pos(0, 2)), "rangeLength": 1, "text": "x"}]
        self.assertEqual(positions.changes(source, utf32, "utf-32"), b"ax\r\nb")
        utf32[0]["rangeLength"] = 2
        with self.assertRaises(ValueError):
            positions.changes(source, utf32, "utf-32")
        self.assertEqual(positions.changes(source, [{"text": "new"}]), b"new")

    def test_invalid_changes(self):
        bad = [
            [{"text": "x", "rangeLength": 0}],
            [{"text": "x", "range": None}],
            [{"text": "x", "range": span(pos(0, 0), pos(0, 1)), "rangeLength": True}],
            [{"text": "x", "range": span(pos(0, 0), pos(0, 1)), "rangeLength": 2}],
            [{"text": "x", "range": span(pos(0, 1), pos(0, 0))}],
            [{"text": "\ud800"}],
            [{"text": "x", "extra": 1}],
            [{"text": "x"}] * (positions.MAX_CHANGES + 1),
            [{"text": "x" * (positions.MAX_SOURCE + 1)}],
            [{"text": "x" * positions.MAX_SOURCE}] * 40,
        ]
        for case, edits in enumerate(bad):
            with self.subTest(case=case), self.assertRaises(ValueError):
                positions.changes(b"a", edits)


if __name__ == "__main__":
    unittest.main()
