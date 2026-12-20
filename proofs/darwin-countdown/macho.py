"""Bounded reader for linked, thin arm64 Mach-O executable images.

Addresses are unslid virtual addresses. This reads link metadata; it does not
verify dyld bindings, signatures, or the behavior of imported functions.
"""

from dataclasses import dataclass
import struct

MAX_FILE = 64 << 20
MAX_COMMANDS = 256
MAX_SYMBOLS = 100000
MAX_SECTIONS = 256


def require(ok, message):
    if not ok:
        raise ValueError(message)


def unpack(fmt, data, offset):
    size = struct.calcsize(fmt)
    require(
        type(offset) is int and 0 <= offset <= len(data) - size, "truncated structure"
    )
    return struct.unpack_from(fmt, data, offset)


def name(raw):
    prefix, _, suffix = raw.partition(b"\0")
    require(not suffix.strip(b"\0"), "invalid padded name")
    try:
        return prefix.decode("ascii")
    except UnicodeDecodeError as error:
        raise ValueError("invalid name") from error


def extent(start, size, limit):
    require(
        type(start) is int
        and type(size) is int
        and 0 <= start <= limit
        and 0 <= size <= limit - start,
        "invalid range",
    )
    return (start, start + size)


def disjoint(ranges):
    ordered = sorted((a, b) for a, b in ranges if a != b)
    require(
        all(b <= c for (_, b), (c, _) in zip(ordered, ordered[1:])),
        "overlapping ranges",
    )


@dataclass(frozen=True)
class Image:
    entry: int
    symbols: dict
    stubs: dict
    got: dict
    text_start: int
    text_end: int
    _raw: bytes
    _code: tuple
    _readable: tuple

    def word(self, pc):
        require(type(pc) is int and pc % 4 == 0, "unaligned instruction")
        for start, end, offset in self._code:
            if start <= pc and pc + 4 <= end:
                return unpack("<I", self._raw, offset + pc - start)[0]
        raise ValueError("instruction outside executable sections")

    def read(self, address, count):
        require(
            type(address) is int and type(count) is int and count >= 0, "invalid read"
        )
        for start, end, offset in self._readable:
            if start <= address and address + count <= end:
                return self._raw[
                    offset + address - start : offset + address - start + count
                ]
        raise ValueError("read outside text data sections")


def parse(raw):
    require(type(raw) is bytes and 32 <= len(raw) <= MAX_FILE, "invalid image")
    magic, cpu, subtype, filetype, ncmds, sizeofcmds, flags, reserved = unpack(
        "<8I", raw, 0
    )
    require(
        magic == 0xFEEDFACF
        and cpu == 0x0100000C
        and subtype & 0x00FFFFFF == 0
        and filetype == 2
        and reserved == 0,
        "expected thin arm64 executable",
    )
    require(
        0 < ncmds <= MAX_COMMANDS and sizeofcmds <= len(raw) - 32,
        "invalid load commands",
    )
    end_cmd = 32 + sizeofcmds
    offset = 32
    segments, sections, special = [], [], {}
    for _ in range(ncmds):
        cmd, size = unpack("<II", raw, offset)
        require(
            size >= 8 and size % 8 == 0 and offset + size <= end_cmd,
            "invalid load command",
        )
        if cmd == 0x19:
            require(size >= 72, "short segment")
            (
                _,
                _,
                segraw,
                vmaddr,
                vmsize,
                fileoff,
                filesize,
                maxprot,
                prot,
                nsects,
                segflags,
            ) = unpack("<II16sQQQQIIII", raw, offset)
            segname = name(segraw)
            require(
                segname
                and nsects <= MAX_SECTIONS
                and size == 72 + 80 * nsects
                and filesize <= vmsize,
                "invalid segment",
            )
            extent(fileoff, filesize, len(raw))
            extent(vmaddr, vmsize, 1 << 64)
            require(prot & ~maxprot == 0, "invalid protection")
            seg = (segname, vmaddr, vmsize, fileoff, filesize, prot)
            require(all(old[0] != segname for old in segments), "duplicate segment")
            segments.append(seg)
            for i in range(nsects):
                values = unpack("<16s16sQQIIIIIIII", raw, offset + 72 + 80 * i)
                (
                    sectraw,
                    ownerraw,
                    addr,
                    length,
                    off,
                    align,
                    reloff,
                    nreloc,
                    secflags,
                    r1,
                    r2,
                    r3,
                ) = values
                sectname, owner = name(sectraw), name(ownerraw)
                require(
                    owner == segname
                    and sectname
                    and align <= 31
                    and addr % (1 << align) == 0
                    and nreloc == 0
                    and reloff == 0,
                    "invalid section",
                )
                require(
                    vmaddr <= addr and addr + length <= vmaddr + vmsize,
                    "section outside segment",
                )
                kind = secflags & 0xFF
                require(kind not in (1, 0xC, 0x12), "zero-fill sections unsupported")
                require(
                    fileoff <= off
                    and off + length <= fileoff + filesize
                    and addr - vmaddr == off - fileoff,
                    "invalid section mapping",
                )
                extent(off, length, len(raw))
                require(
                    all((s[0], s[1]) != (owner, sectname) for s in sections),
                    "duplicate section",
                )
                sections.append(
                    (owner, sectname, addr, length, off, secflags, r1, r2, prot)
                )
        elif cmd in (0x2, 0xB, 0x80000028):
            require(cmd not in special, "duplicate command")
            require(
                size == {0x2: 24, 0xB: 80, 0x80000028: 24}[cmd], "invalid command size"
            )
            special[cmd] = offset
        offset += size
    require(
        offset == end_cmd and set(special) == {0x2, 0xB, 0x80000028}, "missing command"
    )
    disjoint((s[1], s[1] + s[2]) for s in segments)
    disjoint((s[3], s[3] + s[4]) for s in segments)
    disjoint((s[2], s[2] + s[3]) for s in sections)
    disjoint((s[4], s[4] + s[3]) for s in sections)
    lookup = {(s[0], s[1]): s for s in sections}
    require(
        ("__TEXT", "__text") in lookup
        and ("__TEXT", "__stubs") in lookup
        and ("__DATA_CONST", "__got") in lookup,
        "missing sections",
    )
    text, stubs, got = (
        lookup[("__TEXT", "__text")],
        lookup[("__TEXT", "__stubs")],
        lookup[("__DATA_CONST", "__got")],
    )
    require(
        text[8] & 4
        and stubs[8] & 4
        and not got[8] & 4
        and text[3]
        and text[2] % 4 == text[3] % 4 == 0,
        "invalid executable mapping",
    )
    require(
        stubs[5] & 0xFF == 8
        and stubs[7] == 12
        and stubs[3] % 12 == 0
        and got[5] & 0xFF == 6
        and got[3] % 8 == 0,
        "invalid indirect sections",
    )
    _, _, symoff, nsyms, stroff, strsize = unpack("<6I", raw, special[2])
    require(
        0 < nsyms <= MAX_SYMBOLS and 0 < strsize <= MAX_FILE, "invalid symbol table"
    )
    symrange, strrange = (
        extent(symoff, nsyms * 16, len(raw)),
        extent(stroff, strsize, len(raw)),
    )
    dysym = unpack("<20I", raw, special[0xB])
    ilocal, nlocal, iext, nextdef, iundef, nundef = dysym[2:8]
    require(
        ilocal == 0
        and iext == nlocal
        and iundef == iext + nextdef
        and iundef + nundef == nsyms,
        "invalid symbol partitions",
    )
    indirectoff, nindirect = dysym[14:16]
    require(nindirect <= MAX_SYMBOLS, "indirect symbol limit")
    indirectrange = extent(indirectoff, nindirect * 4, len(raw))
    disjoint((symrange, strrange, indirectrange))
    link = next((s for s in segments if s[0] == "__LINKEDIT"), None)
    require(
        link is not None
        and all(
            link[3] <= a <= b <= link[3] + link[4]
            for a, b in (symrange, strrange, indirectrange)
        ),
        "tables outside linkedit",
    )
    require(
        raw[stroff : stroff + 2] == b" \0" or raw[stroff] == 0, "invalid string table"
    )
    strings = raw[stroff : stroff + strsize]
    records, symbols = [], {}
    text_index = sections.index(text) + 1
    for i in range(nsyms):
        strx, typ, sect, desc, value = unpack("<IBBHQ", raw, symoff + i * 16)
        require(strx < strsize, "invalid string index")
        stop = strings.find(b"\0", strx)
        require(stop >= 0, "unterminated symbol")
        try:
            symname = strings[strx:stop].decode("ascii")
        except UnicodeDecodeError as error:
            raise ValueError("invalid symbol") from error
        records.append((symname, typ, sect, value))
        if (
            typ & 0xE == 0xE
            and sect == text_index
            and text[2] <= value < text[2] + text[3]
        ):
            require(
                symname and symname not in symbols and value % 4 == 0,
                "invalid text symbol",
            )
            symbols[symname] = value
    _, _, entryoff, _ = unpack("<IIQQ", raw, special[0x80000028])
    require(text[4] <= entryoff < text[4] + text[3], "entry outside text")
    entry = text[2] + entryoff - text[4]
    require(symbols.get("_main") == entry, "entry does not match main")
    required = (
        "_main",
        "_spx_decl_6c69622e646f776e",
        "_spx_status_arena_push",
        "_spx_rt_contract_with_arguments",
    )
    require(
        all(k in symbols for k in required)
        and len({symbols[k] for k in required}) == len(required),
        "missing or aliased required symbols",
    )

    def indirect(section, width):
        count, start = section[3] // width, section[6]
        require(
            start <= nindirect and count <= nindirect - start,
            "indirect range outside table",
        )
        result = {}
        for i in range(count):
            index = unpack("<I", raw, indirectoff + 4 * (start + i))[0]
            require(iundef <= index < nsyms, "invalid indirect import")
            symname, typ, sect, value = records[index]
            require(
                symname
                and typ & 0x0F == 1
                and sect == 0
                and value == 0
                and symname not in result,
                "invalid imported symbol",
            )
            result[symname] = section[2] + i * width
        return result

    disjoint(((stubs[6], stubs[6] + stubs[3] // 12), (got[6], got[6] + got[3] // 8)))
    stubmap, gotmap = indirect(stubs, 12), indirect(got, 8)
    require(
        {"_printf", "_snprintf"} <= stubmap.keys() and "___stack_chk_guard" in gotmap,
        "missing imports",
    )
    require(set(stubmap) <= set(gotmap), "stub without GOT import")
    code = tuple((s[2], s[2] + s[3], s[4]) for s in (text, stubs))
    readable = tuple(
        (s[2], s[2] + s[3], s[4])
        for s in sections
        if s[0] == "__TEXT" and s[1] in ("__const", "__cstring")
    )
    return Image(
        entry, symbols, stubmap, gotmap, text[2], text[2] + text[3], raw, code, readable
    )
