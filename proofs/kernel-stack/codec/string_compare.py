"""Validate one raw library emission against one closed source comparison.

Accept a bounded, exact surface grammar. Decode literals independently of the
compiler. Only the complete checked bytes can reach the trusted local Node.
"""
import argparse
import hashlib
import json
from pathlib import Path
import runpy
import subprocess

HERE = Path(__file__).resolve().parent
ENVELOPE = runpy.run_path(str(HERE / "string_envelope.py"))
PREFIX = 'module string.compare;\n@id("app.main") fn main() -> i64 { if '
END = ' { 1 } else { 0 } }\n'
SIMPLE = {"n": "\n", "r": "\r", "t": "\t", '"': '"', "'": "'", "\\": "\\"}


def quoted(text, pos):
    if not text.startswith('"', pos):
        raise ValueError("opening quote")
    pos += 1
    chars = []
    while pos < len(text):
        c = text[pos]
        pos += 1
        if c == '"':
            return "".join(chars).encode("utf-8"), pos
        if c != "\\":
            chars.append(c)
            continue
        if text.startswith("u{", pos):
            start = pos + 2
            end = text.find("}", start, start + 7)
            if end <= start or any(x not in "0123456789abcdefABCDEF" for x in text[start:end]):
                raise ValueError("hex digits")
            n = int(text[start:end], 16)
            if 0xd800 <= n <= 0xdfff or n > 0x10ffff:
                raise ValueError("Unicode scalar")
            chars.append(chr(n))
            pos = end + 1
        elif pos < len(text) and text[pos] in SIMPLE:
            chars.append(SIMPLE[text[pos]])
            pos += 1
        else:
            raise ValueError("escape")
    raise ValueError("closing quote")


def decode(source):
    if type(source) is not bytes or len(source) > 256 * 1024:
        raise ValueError("source bound")
    text = source.decode("utf-8")
    if not text.startswith(PREFIX):
        raise ValueError("entry")
    left, pos = quoted(text, len(PREFIX))
    op = text[pos:pos + 4]
    if op not in (" == ", " != "):
        raise ValueError("operator")
    right, pos = quoted(text, pos + 4)
    if text[pos:] != END:
        raise ValueError("branch or suffix")
    return left, right, op == " != "


def validate(source, raw):
    left, right, neq = decode(source)
    ENVELOPE["check"](raw, left, right, neq)
    equal = left == right
    events = [
        ["new", 1024, len(left), left.hex(), 1],
        ["new", 1024 if equal else 1024 + len(left), len(right), right.hex(), 2],
        ["eq", 1, 2, int(equal)],
    ]
    return {"value": str(int(equal != neq)), "events": events}


def program(left, right, neq=False):
    return (PREFIX + '"' + left + ('" != "' if neq else '" == "') + right + '"' + END).encode()


def controls(source, raw):
    corrupt = ENVELOPE["corruptions"](raw, *decode(source))
    cases = [(name, source, bad) for name, bad in corrupt.items()]
    cases += [
        ("other operator", program("abc", "def", True), raw),
        ("other ordered pair", program("def", "abc"), raw),
        ("other branch", source.replace(b"{ 1 }", b"{ 2 }"), raw),
        ("other suffix", source + b" ", raw),
        ("truncated source", source[:len(PREFIX)+2], raw),
    ]
    malformed = (r"\x", r"\u{}", r"\u{D800}", r"\u{110000}", r"\u{0000061}bc")
    for bad in malformed:
        try:
            decode(program(bad, "def"))
        except ValueError:
            continue
        raise AssertionError(f"accepted malformed spelling {bad}")
    for name, src, data in cases:
        try:
            validate(src, data)
        except ValueError:
            continue
        raise AssertionError(f"accepted {name}")
    return len(cases) + len(malformed)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--emit", required=True, type=Path)
    parser.add_argument("--node", required=True, type=Path)
    args = parser.parse_args()
    cases = [
        ("ordered", "abc", "def", False),
        ("inequality", "abc", "def", True),
        ("empty", "", "", False),
        ("empty before NUL", "", r"\u{0}", True),
        ("same bytes", "é", r"\u{e9}", True),
        ("combining", "é", r"e\u{301}", False),
        ("leading BOM", "\ufeff", "", False),
        ("simple", r"""\n\t\r\\\"\'""", "\n\t\r" + r"""\\\"'""", False),
        ("scalar", r"\u{10ffff}", "\U0010ffff", False),
        ("signed boundary", "a" * 7168, "b" * 8192, True),
        ("exact page", "a" * 64512, "", False),
        ("next page", "a" * 64512, "b", True),
    ]
    for name, a, b, neq in cases:
        source = program(a, b, neq)
        raw = subprocess.check_output([args.emit.resolve()], input=source, timeout=30)
        expected = validate(source, raw)
        if name == "ordered":
            print("rejected", controls(source, raw))
        trace = subprocess.check_output([args.node.resolve(), HERE / "string_trace.mjs"],
                                        input=raw, timeout=10)
        if json.loads(trace) != [expected, expected]:
            raise AssertionError(f"host mismatch on {name}")
        print(name, len(raw), expected["value"], hashlib.sha256(raw).hexdigest())


if __name__ == "__main__":
    main()
