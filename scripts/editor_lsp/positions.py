"""Bounded LSP positions and sequential text changes over UTF-8 bytes."""

from array import array
from bisect import bisect_right
import re

TOKEN_LEGEND = {
    "tokenTypes": [
        "function",
        "method",
        "class",
        "struct",
        "enum",
        "enumMember",
        "property",
        "interface",
        "namespace",
    ],
    "tokenModifiers": ["declaration"],
}

MAX_SOURCE = 256 * 1024
MAX_CHANGES = 128
MAX_WORK = 8 * 1024 * 1024
_BREAK = re.compile(b"\r\n|\r|\n")


def _encoding(encoding):
    if encoding not in ("utf-8", "utf-16", "utf-32"):
        raise ValueError("unsupported position encoding")


def _source(source):
    if not isinstance(source, bytes) or len(source) > MAX_SOURCE:
        raise ValueError("invalid source length")
    try:
        source.decode("utf-8")
    except UnicodeError as exc:
        raise ValueError("invalid UTF-8") from exc


class Index:
    def __init__(self, source: bytes, encoding: str = "utf-16"):
        _encoding(encoding)
        _source(source)
        self.encoding = encoding
        self.length = len(source)
        self._source = source
        self.starts = array("I", [0])
        self._ends = array("I")
        for match in _BREAK.finditer(source):
            self._ends.append(match.start())
            self.starts.append(match.end())
        self._ends.append(len(source))
        self._byte_ends = array("I")
        self._unit_ends = array("I")
        if encoding in ("utf-16", "utf-32") and not source.isascii():
            byte = unit = 0
            for char in source.decode("utf-8"):
                width = len(char.encode("utf-8"))
                byte += width
                unit += 1 + (encoding == "utf-16" and ord(char) > 0xFFFF)
                if width > 1:
                    self._byte_ends.append(byte)
                    self._unit_ends.append(unit)

    def _units_at(self, offset):
        i = bisect_right(self._byte_ends, offset)
        if i:
            return offset - (self._byte_ends[i - 1] - self._unit_ends[i - 1])
        return offset

    def _byte_at(self, units):
        i = bisect_right(self._unit_ends, units)
        if i:
            return units + self._byte_ends[i - 1] - self._unit_ends[i - 1]
        return units

    def _boundary(self, offset):
        return offset == self.length or self._source[offset] & 0xC0 != 0x80

    def offset(self, position: dict) -> int:
        if not isinstance(position, dict) or set(position) != {"line", "character"}:
            raise ValueError("invalid position")
        line, character = position["line"], position["character"]
        if (
            type(line) is not int
            or type(character) is not int
            or line < 0
            or line >= len(self.starts)
            or character < 0
        ):
            raise ValueError("invalid position")
        start, end = self.starts[line], self._ends[line]
        if self.encoding == "utf-8":
            offset = start + character
        else:
            offset = self._byte_at(self._units_at(start) + character)
        if offset > end or not self._boundary(offset):
            raise ValueError("position splits character or exceeds line")
        return offset

    def position(self, offset: int) -> dict:
        if type(offset) is not int or not 0 <= offset <= self.length:
            raise ValueError("invalid offset")
        line = bisect_right(self.starts, offset) - 1
        if offset > self._ends[line]:
            raise ValueError("offset inside line ending")
        if not self._boundary(offset):
            raise ValueError("offset splits character")
        if self.encoding == "utf-8":
            character = offset - self.starts[line]
        else:
            character = self._units_at(offset) - self._units_at(self.starts[line])
        return {"line": line, "character": character}

    def range(self, start: int, end: int) -> dict:
        if type(start) is not int or type(end) is not int or start > end:
            raise ValueError("invalid range")
        return {"start": self.position(start), "end": self.position(end)}


def changes(source: bytes, edits: list, encoding: str = "utf-16") -> bytes:
    _encoding(encoding)
    _source(source)
    if not isinstance(edits, list) or len(edits) > MAX_CHANGES:
        raise ValueError("invalid changes")
    current = source
    work = len(source)
    for edit in edits:
        if (
            not isinstance(edit, dict)
            or "text" not in edit
            or set(edit) - {"text", "range", "rangeLength"}
            or not isinstance(edit["text"], str)
        ):
            raise ValueError("invalid change")
        try:
            replacement = edit["text"].encode("utf-8")
        except UnicodeError as exc:
            raise ValueError("invalid replacement") from exc
        if len(replacement) > MAX_SOURCE:
            raise ValueError("replacement too large")
        work += len(current) + len(replacement)
        if work > MAX_WORK:
            raise ValueError("work limit exceeded")
        if "range" not in edit:
            if "rangeLength" in edit:
                raise ValueError("rangeLength requires range")
            candidate = replacement
        else:
            span = edit["range"]
            if not isinstance(span, dict) or set(span) != {"start", "end"}:
                raise ValueError("invalid range")
            index = Index(current, encoding)
            start, end = index.offset(span["start"]), index.offset(span["end"])
            if start > end:
                raise ValueError("reversed range")
            if "rangeLength" in edit:
                length = edit["rangeLength"]
                if type(length) is not int or length < 0:
                    raise ValueError("invalid rangeLength")
                removed = current[start:end].decode("utf-8")
                actual = (
                    len(current[start:end])
                    if encoding == "utf-8"
                    else len(removed)
                    if encoding == "utf-32"
                    else sum(1 + (ord(c) > 0xFFFF) for c in removed)
                )
                if length != actual:
                    raise ValueError("rangeLength mismatch")
            if len(current) - (end - start) + len(replacement) > MAX_SOURCE:
                raise ValueError("candidate too large")
            candidate = current[:start] + replacement + current[end:]
        current = candidate
    return current
