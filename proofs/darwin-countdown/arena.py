"""Extract the depth record, status push, and reached ASCII validator blocks."""

from pathlib import Path

from decode import decode
from macho import require
from machine import DOMAIN, PUSH, check_import

UTF8 = "_spx_status_domain_is_utf8"
SCHEMA = b"semaprax.status.v1"
REQUIRED = tuple(
    f"'LinkedTransfer.Arena.{name}' does not depend on any axioms"
    for name in ("linked", "committed", "token_eq", "full")
)


def document(image):
    push = image.symbols.get(PUSH)
    utf = image.symbols.get(UTF8)
    require(
        type(push) is int
        and type(utf) is int
        and image.text_start <= push
        and push + 0x154 == utf
        and utf + 0x148 <= image.text_end,
        "arena text range",
    )
    words = [image.word(push + off) for off in range(0, 0x154, 4)]
    ascii_words = [
        (off, image.word(utf + off))
        for off in (*range(0, 0x24, 4), 0x13C, 0x140, 0x144)
    ]
    imports = {
        name: check_import(image, name) for name in ("_strcmp", "_memcpy", "_bzero")
    }
    for off, target in (
        (0x44, imports["_strcmp"]),
        (0xC0, utf),
        (0x124, imports["_memcpy"]),
        (0x13C, imports["_bzero"]),
    ):
        require(
            decode(push + off, words[off // 4]) == ("bl", target), "arena call target"
        )
    require(
        decode(push + 0xD0, words[0xD0 // 4]) == ("b.cond", 2, push + 0x4C)
        and decode(utf + 0x20, ascii_words[8][1]) == ("tbz", 8, 31, utf + 0xC)
        and words[0x144 // 4 : 0x150 // 4] == [0xB90026F8, 0x52800020, 0xB90002D8],
        "arena guard or publication drift",
    )
    page = (push + 0x38) & ~4095
    schema = image.read(page + 0xF3F, len(SCHEMA) + 1)
    domain = image.read(page + 0xEF3, len(DOMAIN) + 1)
    require(
        schema == SCHEMA + b"\0" and domain == DOMAIN + b"\0", "arena record strings"
    )
    # Only integers read from the bounded image become Lean syntax.
    suffix = f"""
namespace LinkedTransfer.Arena
def code : List Nat := {words}
def asciiCode : List (Nat × Nat) := {ascii_words}
def validator : Nat := {utf}
def strcmpStub : Nat := {imports["_strcmp"]}
def memcpyStub : Nat := {imports["_memcpy"]}
def bzeroStub : Nat := {imports["_bzero"]}
def schema : List Nat := {list(schema)}
def domain : List Nat := {list(domain)}
end LinkedTransfer.Arena
"""
    return suffix + Path(__file__).with_name("Arena.lean").read_text(), {
        "push": push,
        "push_words": words,
        "utf8": utf,
        "ascii_words": ascii_words,
        "imports": imports,
        "schema": schema[:-1].decode("ascii"),
        "domain": domain[:-1].decode("ascii"),
    }
