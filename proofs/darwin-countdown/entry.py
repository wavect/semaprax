"""Checked extraction of the countdown entry prefix up through its BL."""

from pathlib import Path

from macho import require

HERE = Path(__file__).resolve().parent
HELPER = "_spx_decl_6c69622e646f776e"
REQUIRED = (
    "'LinkedEntry.linked' depends on axioms: [propext]",
    "'LinkedEntry.handoff' depends on axioms: [propext, Classical.choice, Quot.sound]",
    "'LinkedEntry.arena_ready' depends on axioms: [propext, Classical.choice, Quot.sound]",
    "'LinkedEntry.countdown' depends on axioms: [propext, Classical.choice, Quot.sound]",
)

# Fail cheaply on layout drift. The generated Lean unit checks the
# extracted words and decodes the immediates independently.
PREFIX = (
    0xA9BD57F6,
    0xA9014FF4,
    0xA9027BFD,
    0x910083FD,
    0xD12743FF,
    0x90000028,
    0xF9400508,
    0xF9400108,
    0xF81D83A8,
    0x6F00E400,
    0xAD0103E0,
    0xAD0203E0,
    0x3D801BE0,
    0xA9077FFF,
    0x528B0868,
    0x72AA6A08,
    0xB90023E8,
    0x52800028,
    0x4E080D01,
    0x3C8283E1,
    0x910203E9,
    0xF9001FE9,
    0xB90043E8,
    0x3C8443E0,
    0x3C8543E0,
    0xB90073E8,
    0x910083E0,
    0x9101E3E2,
)


def document(image, n):
    require(type(n) is int and 1 <= n < 65536, "bad countdown argument")
    start = image.entry
    callee = image.symbols.get(HELPER)
    require(
        image.symbols.get("_main") == start
        and type(start) is int
        and type(callee) is int
        and 0 <= image.text_start <= start
        and start % 4 == 0
        and start + 120 <= callee < image.text_end <= 1 << 64,
        "bad countdown entry layout",
    )
    slot = image.got.get("___stack_chk_guard")
    require(
        type(slot) is int
        and slot == ((start + 20) & ~4095) + 16384 + 8
        and slot + 8 <= 1 << 64,
        "bad entry guard slot",
    )
    words = [image.word(start + i * 4) for i in range(30)]
    require(
        all(type(w) is int and 0 <= w < 1 << 32 for w in words)
        and tuple(words[:28]) == PREFIX
        and words[28] == 0x52800001 + (n << 5)
        and words[29] == 0x94000095
        and start + 116 + 4 * (words[29] & 0x3FFFFFF) == callee,
        "unexpected countdown entry words",
    )
    data = f"""
namespace LinkedEntry
def address : Nat := {start}
def argument : Nat := {n}
def guardSlot : Nat := {slot}
def code : List Nat := {words}
end LinkedEntry
"""
    return data + (HERE / "Entry.lean").read_text(), dict(
        entry=start,
        argument=n,
        words=words,
        helper=callee,
        continuation=start + 120,
        guard_slot=slot,
    )
