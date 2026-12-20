"""Construct and validate the bounded postfix demo's exact x86-64 ELF image."""

import struct

from common import CheckedFailure
from postfix_oracle import Refusal
from x86_grammar import encode

SUFFIX = bytes.fromhex("b801000000bf010000004889e6ba080000000f05b83c00000031ff0f05")
BASE = 0x400000
ENTRY = 0x400078


# Retain the original bytes solely for the published ninth-review comparison.
def link(code: bytes) -> bytes:
    return _assemble(code, SUFFIX)


CHECKED_SUFFIX = bytes.fromhex(
    "b801000000bf010000004889e6ba080000000f054883f808400f95c7b83c0000000f05"
)


def link_checked(code: bytes) -> bytes:
    return _assemble(code, CHECKED_SUFFIX)


def _assemble(code: bytes, suffix: bytes) -> bytes:
    if not isinstance(code, bytes) or len(code) > 31 * 7:
        raise CheckedFailure("x86_image", "invalid expression code")
    length = 120 + len(code) + len(suffix)
    ident = b"\x7fELF\x02\x01\x01" + b"\0" * 9
    header = struct.pack("<16sHHIQQQIHHHHHH", ident, 2, 62, 1, ENTRY, 64, 0, 0, 64, 56, 1, 0, 0, 0)
    program = struct.pack("<IIQQQQQQ", 1, 5, 0, BASE, BASE, length, length, 4096)
    return header + program + code + suffix


def validate(source: bytes, image: bytes) -> None:
    try:
        expected = link(encode(source))
    except Refusal as error:
        raise CheckedFailure("x86_image", f"invalid expression at {error.ordinal}") from error
    if not isinstance(image, bytes) or image != expected:
        raise CheckedFailure("x86_image", "image differs from the exact expected bytes")
