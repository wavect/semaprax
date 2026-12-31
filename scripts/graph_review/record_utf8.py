"""One solver character per UTF-8 byte, including zero and backslash."""

from dataclasses import dataclass

import z3

from regression import require


def encode(value):
    # Stay outside Z3's ASCII escape syntax, including literal backslash-u.
    return z3.StringVal("".join(chr(256 + b) for b in value.encode("utf-8")))


def valid_utf8():
    """Canonical UTF-8 only. Exclude overlong sequences, surrogates and > U+10FFFF."""

    def span(lo, hi):
        return z3.Range(chr(256 + lo), chr(256 + hi))

    tail = span(0x80, 0xBF)
    return z3.Star(
        z3.Union(
            span(0, 0x7F),
            z3.Concat(span(0xC2, 0xDF), tail),
            z3.Concat(span(0xE0, 0xE0), span(0xA0, 0xBF), tail),
            z3.Concat(span(0xE1, 0xEC), tail, tail),
            z3.Concat(span(0xED, 0xED), span(0x80, 0x9F), tail),
            z3.Concat(span(0xEE, 0xEF), tail, tail),
            z3.Concat(span(0xF0, 0xF0), span(0x90, 0xBF), tail, tail),
            z3.Concat(span(0xF1, 0xF3), tail, tail, tail),
            z3.Concat(span(0xF4, 0xF4), span(0x80, 0x8F), tail, tail),
        )
    )


def decode(value, maximum):
    length = z3.simplify(z3.Length(value))
    if not z3.is_int_value(length) or not 0 <= length.as_long() <= maximum:
        return None
    data = bytearray()
    for i in range(length.as_long()):
        code = z3.simplify(z3.StrToCode(z3.SubString(value, i, 1)))
        if not z3.is_int_value(code) or not 256 <= code.as_long() < 512:
            return None
        data.append(code.as_long() - 256)
    try:
        return data.decode("utf-8")
    except UnicodeDecodeError:
        return None


@dataclass(frozen=True)
class Field:
    length: object
    data: object
    choices: list

    def literal(self, value):
        require(
            isinstance(value, str) and value in self.choices,
            "unsupported dynamic text pattern",
        )
        return encode(value)

    def starts(self, value):
        return z3.PrefixOf(self.literal(value), self.data)

    def contains(self, value):
        return z3.Contains(self.data, self.literal(value))

    def ends(self, value):
        return z3.SuffixOf(self.literal(value), self.data)
