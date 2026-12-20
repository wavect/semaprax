"""Strict decoder for the A64 subset used by the linked countdown proof.

Registers are 0..31; instruction semantics determine SP versus zero register.
Offsets are signed bytes, branch targets are absolute VAs. Pair modes are
0 (offset), 1 (post-index), 2 (pre-index). Widths are in bits.
"""


def signed(value, bits):
    return value - (1 << bits) if value & (1 << (bits - 1)) else value


def decode(pc, word):
    if (
        type(pc) is not int
        or pc < 0
        or pc >= 1 << 64
        or pc % 4
        or type(word) is not int
        or not 0 <= word < 1 << 32
    ):
        raise ValueError("invalid instruction input")
    rd, rn, rm = word & 31, (word >> 5) & 31, (word >> 16) & 31
    if word & 0x7C000000 == 0x14000000:
        return ("bl" if word >> 31 else "b", pc + signed(word & 0x3FFFFFF, 26) * 4)
    if word & 0xFF000010 == 0x54000000:
        cond = word & 15
        if cond >= 14:
            raise ValueError("unsupported condition")
        return ("b.cond", cond, pc + signed((word >> 5) & 0x7FFFF, 19) * 4)
    if word & 0x7E000000 == 0x34000000:
        return (
            "cbnz" if word & (1 << 24) else "cbz",
            64 if word >> 31 else 32,
            rd,
            pc + signed((word >> 5) & 0x7FFFF, 19) * 4,
        )
    if word & 0x7E000000 == 0x36000000:
        return (
            "tbnz" if word & (1 << 24) else "tbz",
            rd,
            ((word >> 31) << 5) | ((word >> 19) & 31),
            pc + signed((word >> 5) & 0x3FFF, 14) * 4,
        )
    if word & 0xFFFFFC1F == 0xD65F0000:
        return ("ret", rn)
    if word & 0x9F000000 == 0x90000000:
        imm = ((word >> 5) & 0x7FFFF) << 2 | ((word >> 29) & 3)
        return ("adrp", rd, (pc & ~4095) + signed(imm, 21) * 4096)
    if word & 0x1F800000 == 0x11000000:
        width = 64 if word >> 31 else 32
        op = (
            ("adds" if word & (1 << 29) else "add")
            if not word & (1 << 30)
            else ("subs" if word & (1 << 29) else "sub")
        )
        imm = (word >> 10) & 4095
        if word & (1 << 22):
            imm <<= 12
        return (op, width, rd, rn, imm)
    if word & 0xFFE08000 == 0x9BA00000:
        return ("umaddl", rd, rn, rm, (word >> 10) & 31)
    if (
        word & 0x7F20001F == 0x6B00001F
        and ((word >> 10) & 63) == 0
        and not word & 0x00C00000
    ):
        return ("cmp_reg", 64 if word >> 31 else 32, rn, rm)
    if word & 0x7FE0FFE0 == 0x2A0003E0:
        return ("mov", 64 if word >> 31 else 32, rd, rm)
    if word & 0x7F800000 in (0x52800000, 0x72800000):
        width = 64 if word >> 31 else 32
        shift = ((word >> 21) & 3) * 16
        if shift >= width:
            raise ValueError("invalid wide move")
        return (
            "movk" if word & 0x20000000 else "movz",
            width,
            rd,
            (word >> 5) & 65535,
            shift,
        )
    if word & 0xFFFFFFE0 == 0x6F00E400:
        return ("movi_zero", rd)
    if word & 0xFFFFFC00 == 0x4E080C00:
        return ("dup_2d", rd, rn)
    if word & 0x3A000000 == 0x28000000:
        mode = (word >> 23) & 3
        vector = (word >> 26) & 1
        opc = (word >> 30) & 3
        if mode == 0 or (vector and opc != 2) or (not vector and opc not in (0, 2)):
            raise ValueError("unsupported pair")
        width = 128 if vector else (64 if opc == 2 else 32)
        offset = signed((word >> 15) & 127, 7) * (width // 8)
        return (
            "ldp" if word & (1 << 22) else "stp",
            width,
            rd,
            (word >> 10) & 31,
            rn,
            offset,
            {1: 1, 2: 0, 3: 2}[mode],
        )
    # Unsigned immediate scalar byte, word, doubleword and Q vector.
    forms = {
        0x39000000: ("str", 8),
        0x39400000: ("ldr", 8),
        0xB9000000: ("str", 32),
        0xB9400000: ("ldr", 32),
        0xF9000000: ("str", 64),
        0xF9400000: ("ldr", 64),
        0x3D800000: ("str", 128),
        0x3DC00000: ("ldr", 128),
    }
    form = forms.get(word & 0xFFC00000)
    if form:
        op, width = form
        return (op, width, rd, rn, ((word >> 10) & 4095) * (width // 8))
    # Unscaled, no writeback.
    forms = {
        0x38000000: ("str", 8),
        0x38400000: ("ldr", 8),
        0xB8000000: ("str", 32),
        0xB8400000: ("ldr", 32),
        0xF8000000: ("str", 64),
        0xF8400000: ("ldr", 64),
        0x3C800000: ("str", 128),
        0x3CC00000: ("ldr", 128),
    }
    form = forms.get(word & 0xFFE00C00)
    if form:
        op, width = form
        return (op, width, rd, rn, signed((word >> 12) & 511, 9))
    raise ValueError("unsupported A64 instruction")
