"""Map strict JSON token byte offsets to RFC 6901 instance pointers."""

import json
import re

from admission import expect, pointer

_NUMBER = re.compile(rb"-?(?:0|[1-9][0-9]*)(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?")
_SPACE = b" \t\r\n"


def locations(raw: bytes) -> dict[int, str]:
    """Validate a bounded JSON document and return its value and key locations.

    Offsets are measured in the original UTF-8 bytes, including whitespace.
    Numbers are scanned as lexemes and never converted to Python numbers.
    """
    expect(type(raw) is bytes and len(raw) <= 4096, "input-size")
    try:
        raw.decode("utf-8")
    except UnicodeDecodeError:
        expect(False, "invalid-json")
    result = {}
    end = len(raw)
    pos = 0

    def space():
        nonlocal pos
        while pos < end and raw[pos] in _SPACE:
            pos += 1

    def string():
        nonlocal pos
        start = pos
        expect(pos < end and raw[pos] == 34, "invalid-json")
        pos += 1
        while pos < end:
            byte = raw[pos]
            if byte == 34:
                pos += 1
                try:
                    value = json.loads(raw[start:pos].decode("utf-8"))
                    value.encode("utf-8")  # Reject unpaired surrogate escapes.
                    return value
                except (ValueError, UnicodeError):
                    expect(False, "invalid-json")
            if byte == 92:
                pos += 1
                expect(pos < end, "invalid-json")
            pos += 1
        expect(False, "invalid-json")

    def value(path, depth):
        nonlocal pos
        space()
        expect(pos < end, "invalid-json")
        result[pos] = path
        byte = raw[pos]
        if byte == 34:
            string()
        elif byte in (91, 123):
            expect(depth < 32, "invalid-json")
            obj = byte == 123
            closing = 125 if obj else 93
            pos += 1
            space()
            if pos < end and raw[pos] == closing:
                pos += 1
                return
            keys = set()
            index = 0
            while True:
                space()
                if obj:
                    start = pos
                    key = string()
                    expect(key not in keys, "duplicate-key")
                    keys.add(key)
                    child = pointer(path, key)
                    result[start] = child
                    space()
                    expect(pos < end and raw[pos] == 58, "invalid-json")
                    pos += 1
                else:
                    child = pointer(path, index)
                    index += 1
                value(child, depth + 1)
                space()
                expect(pos < end, "invalid-json")
                if raw[pos] == closing:
                    pos += 1
                    return
                expect(raw[pos] == 44, "invalid-json")
                pos += 1
        else:
            match = _NUMBER.match(raw, pos)
            if match:
                pos = match.end()
            else:
                for literal in (b"true", b"false", b"null"):
                    if raw.startswith(literal, pos):
                        pos += len(literal)
                        break
                else:
                    expect(False, "invalid-json")

    value("", 0)
    space()
    expect(pos == end, "invalid-json")
    return result
