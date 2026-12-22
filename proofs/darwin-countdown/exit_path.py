"""Bind the reached Darwin main return paths to their linked code and data."""

from pathlib import Path

from decode import decode
from macho import require
from machine import DOMAIN, FORMAT, check_import

HERE = Path(__file__).resolve().parent
REQUIRED = (
    "'LinkedExit.decoded' depends on axioms: [propext]",
    "'LinkedExit.linked' does not depend on any axioms",
    "'LinkedExit.success' depends on axioms: [propext, Quot.sound]",
    "'LinkedExit.failure' depends on axioms: [propext, Classical.choice, Quot.sound]",
    "'LinkedExit.guard_failure' depends on axioms: [propext]",
)

# Offsets from _main. Only the two reached paths and guard failure call.
BLOCKS = {
    0x78: (0x35000220, 0xF9403FE8, 0xB4000868),
    0xBC: (
        0xB94073E8,
        0x34001008,
        0xB94047E8,
        0x6B08001F,
        0x540003C8,
        0xF9401FE8,
        0xB4000388,
        0x51000409,
        0x5280A90A,
        0x9BAA2134,
        0x39550288,
        0xB9401689,
        0x7100093F,
        0x540005E0,
        0x7100053F,
        0x54000761,
    ),
    0x160: (
        0xF85D83A8,
        0x90000029,
        0xF9400529,
        0xF9400129,
        0xEB08013F,
        0x54000A81,
        0x912743FF,
        0xA9427BFD,
        0xA9414FF4,
        0xA8C357F6,
        0xD65F03C0,
    ),
    0x18C: (
        0xB94073E8,
        0x34000988,
        0xF90003FF,
        0x90000000,
        0x913A4000,
        0x940001FB,
        0x52800000,
        0x17FFFFEE,
    ),
    0x1E4: (
        0xF9400693,
        0x90000001,
        0x913BCC21,
        0xAA1303E0,
        0x940001EC,
        0xB9401295,
        0x90000028,
        0xF9400908,
        0x340001E0,
    ),
    0x240: (
        0xF9400114,
        0x710006BF,
        0x540000C1,
        0x52802008,
        0xF90003E8,
        0xB0000001,
        0x9104E421,
        0x14000015,
    ),
    0x2B0: (0xAA1403E0, 0x940001AD, 0x52800920, 0x17FFFFA9),
    0x2C4: (0x940001A0,),
}
CALLS = {
    0x1A0: "_printf",
    0x1F4: "_strcmp",
    0x2B4: "_fprintf",
    0x2C4: "___stack_chk_fail",
}


def document(image):
    start = image.entry
    require(
        type(start) is int
        and start % 4 == 0
        and image.symbols.get("_main") == start
        and 0 <= image.text_start <= start
        and start + 0x2C8 <= image.text_end <= 1 << 64,
        "bad exit range",
    )
    words = []
    for base, block in BLOCKS.items():
        for i, expected in enumerate(block):
            offset = base + 4 * i
            word = image.word(start + offset)
            require(type(word) is int and word == expected, "exit instruction drift")
            words.append((offset, word))
    imports = {}
    for offset, name in CALLS.items():
        stub = check_import(image, name)
        require(
            type(stub) is int
            and decode(start + offset, dict(words)[offset]) == ("bl", stub),
            "exit call target",
        )
        imports[name] = stub
    page = (start + 0x198) & ~4095
    guard = image.got.get("___stack_chk_guard")
    stderr = image.got.get("___stderrp")
    require(
        type(guard) is int
        and type(stderr) is int
        and guard == page + 0x4008
        and stderr == page + 0x4010,
        "exit data import drift",
    )
    formats = {}
    for offset, key, value in (
        (0xE90, "stdout", b"%lld\n"),
        (0xEF3, "domain", DOMAIN),
        (0x1139, "stderr", FORMAT),
    ):
        data = image.read(page + offset, len(value) + 1)
        require(data == value + b"\0", "exit string drift")
        formats[key] = list(data)
    generated = f"""
namespace LinkedExit
def words : List (Nat × Nat) := {words}
def printfStub : Nat := {imports["_printf"]}
def fprintfStub : Nat := {imports["_fprintf"]}
def strcmpStub : Nat := {imports["_strcmp"]}
def failStub : Nat := {imports["___stack_chk_fail"]}
def guardSlot : Nat := {guard}
def stderrSlot : Nat := {stderr}
def outBytes : List Nat := {formats["stdout"]}
def errorBytes : List Nat := {formats["stderr"]}
def domainBytes : List Nat := {formats["domain"]}
end LinkedExit
"""
    return generated + (HERE / "Exit.lean").read_text(), dict(
        entry=start,
        words=words,
        imports=imports,
        formats=formats,
        guard_slot=guard,
        stderr_slot=stderr,
    )
