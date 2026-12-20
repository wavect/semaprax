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
        for encoding in ("utf-8", "utf-16"):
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
            positions.Index(b"", "utf-32")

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
