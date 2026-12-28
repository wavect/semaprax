"""Exact raw Wasm envelope for a closed comparison of two String literals.

The caller supplies decoded UTF-8 bytes and the source operator. This checks
the entire canonical byte sequence, including both instruction and data order.
It assumes a single main with i64 branches 1 and 0, the base ten imports and
no custom sections. Source admission, host semantics and execution are separate.
"""

from pathlib import Path
import runpy


LINKS = runpy.run_path(str(Path(__file__).with_name("rust_links.py")))
leb = LINKS["leb"]
BASE = 1024
MAGIC = b"\0asm\x01\0\0\0"


def _vector(data):
    return leb(len(data)) + data


def _section(tag, data):
    return bytes([tag]) + _vector(data)


def _headers():
    signatures = (*LINKS["BASE"], LINKS["MAIN"])
    types = leb(len(signatures)) + b"".join(
        b"\x60" + _vector(params) + _vector(results) for params, results in signatures
    )
    entries = LINKS["IMPORTS"]
    imports = leb(len(entries)) + b"".join(
        _vector(b"env") + _vector(name) + b"\x00" + leb(index) for name, index in entries
    )
    # Both the worker (10) and the reset wrapper (11) use type 5, () -> i64.
    return MAGIC + _section(1, types) + _section(2, imports) + _section(3, b"\x02\x05\x05")


def _literal(offset, size):
    def i32(n):
        return b"\x41" + leb(n if n < 2**31 else n - 2**32, signed=True)

    return i32(offset) + i32(size) + b"\x10\x07"


# One mutable i32 depth global. Each call consumes one unit, checks the
# unsigned bound 256 and invokes contract_fail(18) then unreachable on excess.
INC = b"\x23\x00\x41\x01\x6a\x24\x00"
GUARD = b"\x23\x00\x41\x80\x02\x4b\x04\x40\x41\x12\x10\x06\x00\x0b"
DEC = b"\x23\x00\x41\x01\x6b\x24\x00"
BRANCH = b"\x04\x7e\x42\x01\x05\x42\x00\x0b"
WRAPPER = b"\x00\x41\x00\x24\x00\x10\x0a\x0b"


def _parts(left, right, neq):
    # Intern in visitation order. Empty and nonempty entries can share a pointer.
    extra = b"" if left == right else right
    size = len(left) + len(extra)
    end = BASE + size
    if end >= 2**32:
        raise ValueError("literal table end exceeds memory32")
    pages = (end + 65535) // 65536
    yield "header, types, imports and declarations", _headers()
    yield "memory", _section(5, b"\x01\x00" + leb(pages))
    yield "depth global", _section(6, b"\x01\x7f\x01\x41\x00\x0b")
    yield "exports", _section(7, b"\x02" + _vector(b"semaprax_main") + b"\x00\x0b"
                              + _vector(b"memory") + b"\x02\x00")
    second = BASE if left == right else BASE + len(left)
    worker = (
        b"\x01\x01\x7e" + INC + GUARD  # one i64 result local
        + _literal(BASE, len(left)) + _literal(second, len(right))
        + b"\x10\x08" + (b"\x45" if neq else b"") + BRANCH
        + b"\x21\x00" + DEC + b"\x20\x00\x0b"
    )
    yield "code", _section(10, b"\x02" + _vector(worker) + _vector(WRAPPER))
    # One active segment in memory 0. Keep the two payload slices separate
    # so checking never constructs a second full module or copies its data.
    init = b"\x01\x00\x41\x80\x08\x0b" + leb(size)
    if len(init) + size >= 2**32:
        raise ValueError("data section exceeds u32")
    yield "data header", b"\x0b" + leb(len(init) + size) + init
    yield "first literal", left
    yield "second distinct literal", extra


def check(raw: bytes, left: bytes, right: bytes, neq: bool) -> None:
    if any(type(x) is not bytes for x in (raw, left, right)) or type(neq) is not bool:
        raise ValueError("expected module bytes, two UTF-8 byte strings and a Boolean")
    for value in (left, right):
        value.decode("utf-8", errors="strict")
    pos = 0
    for name, expected in _parts(left, right, neq):
        if not raw.startswith(expected, pos):
            raise ValueError(f"unexpected {name} at byte {pos}")
        pos += len(expected)
    if pos != len(raw):
        raise ValueError("trailing bytes after active segment")


def corruptions(raw: bytes, left: bytes, right: bytes, neq: bool) -> dict[str, bytes]:
    """Single-fault controls for the abc == def capture, including valid Wasm."""
    check(raw, left, right, neq)
    if (left, right, neq) != (b"abc", b"def", False):
        raise ValueError("controls require abc == def")

    def change(site, replacement):
        if raw.count(site) != 1 or site == replacement:
            raise ValueError("ambiguous corruption site")
        return raw.replace(site, replacement, 1)

    a, b = _literal(BASE, 3), _literal(BASE + 3, 3)
    return {
        "shifted constructor": change(a, a[:-1] + b"\x08"),
        "shifted equality": change(b + b"\x10\x08", b + b"\x10\x09"),
        "swapped operands": change(a + b, b + a),
        "wrong offset": change(b, _literal(BASE + 2, 3)),
        "wrong length": change(a, _literal(BASE, 2)),
        "altered active data": change(left + right, left + b"deg"),
        "reversed result": change(BRANCH, b"\x04\x7e\x42\x00\x05\x42\x01\x0b"),
        "wrong import type": change(b"spx_string_new\0\x03", b"spx_string_new\0\x01"),
        "depth limit": change(GUARD, GUARD.replace(b"\x80\x02", b"\x81\x02")),
        "depth cleanup": change(DEC, INC),
        "reset": change(WRAPPER, WRAPPER.replace(b"\x41\x00", b"\x41\x01")),
        "bypass wrapper": change(b"semaprax_main\0\x0b", b"semaprax_main\0\x0a"),
        "memory size": change(_section(5, b"\x01\x00\x01"), _section(5, b"\x01\x00\x02")),
        "truncated": raw[:-1],
        "extra section": raw + _section(0, b"\x00"),
    }
