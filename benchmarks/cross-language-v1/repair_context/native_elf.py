"""Read exact x86-64 ELF symbols and resolve printf through its PLT relocation."""

import struct

from common import CheckedFailure

MAX_BYTES = 64 * 1024 * 1024


def need(condition, reason):
    if not condition:
        raise CheckedFailure("native_elf", reason)


def inspect_elf(image: bytes) -> dict:
    need(isinstance(image, bytes) and 64 <= len(image) <= MAX_BYTES, "file size")
    need(image[:7] == b"\x7fELF\x02\x01\x01", "ELF identification")
    typ, machine, version, _, phoff, shoff, _, ehsize, phentsize, phnum, shentsize, shnum, shstr = (
        struct.unpack_from("<HHIQQQIHHHHHH", image, 16)
    )
    need(typ in (2, 3) and machine == 62 and version == 1, "target")
    need(
        ehsize == 64
        and phentsize == 56
        and shentsize == 64
        and 0 < phnum <= 1024
        and 0 < shnum <= 4096
        and shstr < shnum,
        "header counts",
    )
    need(phoff + phnum * 56 <= len(image) and shoff + shnum * 64 <= len(image), "table bounds")
    loads = []
    for i in range(phnum):
        kind, flags, offset, addr, _, size, memsize, align = struct.unpack_from(
            "<IIQQQQQQ", image, phoff + i * 56
        )
        if kind == 1:
            need(size <= memsize and offset + size <= len(image), "load bounds")
            need(
                align in (0, 1) or (align & (align - 1) == 0 and offset % align == addr % align),
                "load alignment",
            )
            loads.append((addr, size, memsize, offset, flags))
    need(bool(loads), "no load segments")

    def mapped(address, length, *, executable=False, readonly=False, writable=False):
        matches = [
            (off + address - va, flags)
            for va, size, _, off, flags in loads
            if va <= address and address + length <= va + size
        ]
        need(len(matches) == 1, "unmapped or ambiguous virtual range")
        offset, flags = matches[0]
        need(not executable or flags & 1, "non-executable range")
        need(not readonly or flags & 4 and not flags & 2, "writable or unreadable data")
        need(not writable or flags & 2, "relocation target not writable")
        return offset

    sections = []
    for i in range(shnum):
        section = struct.unpack_from("<IIQQQQIIQQ", image, shoff + 64 * i)
        name, kind, flags, addr, offset, size, link, info, align, entsize = section
        need(kind == 8 or offset + size <= len(image), "section bounds")
        sections.append(section)
    strings = sections[shstr]
    need(strings[1] == 3, "section name string table")
    name_data = image[strings[4] : strings[4] + strings[5]]

    def string(data, index):
        need(index < len(data), "string offset")
        end = data.find(b"\0", index)
        need(end >= 0, "unterminated string")
        return data[index:end]

    by_name = {}
    for section in sections:
        name = string(name_data, section[0])
        if name:
            need(name not in by_name, "duplicate section name")
            by_name[name] = section

    def symbols(section):
        need(
            section[1] in (2, 11)
            and section[9] == 24
            and section[5] % 24 == 0
            and section[6] < shnum,
            "symbol table",
        )
        names = sections[section[6]]
        need(names[1] == 3, "symbol string table")
        data = image[names[4] : names[4] + names[5]]
        result = []
        for offset in range(section[4], section[4] + section[5], 24):
            name, info, other, shndx, value, size = struct.unpack_from("<IBBHQQ", image, offset)
            result.append((string(data, name), info, other, shndx, value, size))
        return result

    need(
        b".symtab" in by_name and b".dynsym" in by_name and b".plt" in by_name,
        "missing symbols or PLT",
    )
    symtab = symbols(by_name[b".symtab"])
    dynsec = by_name[b".dynsym"]
    dynsym = symbols(dynsec)
    result = {}
    for name in (b"main", b"spx_rt_add", b"spx_rt_sub", b"spx_rt_mul"):
        found = [row for row in symtab if row[0] == name]
        need(
            len(found) <= 1 and (name != b"main" or len(found) == 1),
            "missing or duplicate function",
        )
        if not found:
            continue
        _, info, _, index, value, size = found[0]
        need(
            info == (0x12 if name == b"main" else 0x02)
            and 0 < index < shnum
            and 0 < size <= 1024 * 1024,
            "function symbol",
        )
        sec = sections[index]
        need(sec[2] & 4 and sec[3] <= value and value + size <= sec[3] + sec[5], "function section")
        offset = mapped(value, size, executable=True)
        need(offset == sec[4] + value - sec[3], "function mapping")
        result[name.decode()] = (value, image[offset : offset + size])

    rela = by_name.get(b".rela.plt")
    need(
        rela is not None and rela[1] == 4 and rela[9] == 24 and rela[5] % 24 == 0, "PLT relocations"
    )
    need(rela[6] < shnum and sections[rela[6]] == dynsec, "PLT symbol table link")
    targets = []
    for offset in range(rela[4], rela[4] + rela[5], 24):
        target, info, _ = struct.unpack_from("<QQq", image, offset)
        idx, kind = info >> 32, info & 0xFFFFFFFF
        need(idx < len(dynsym), "relocation symbol")
        if dynsym[idx][0] == b"printf":
            need(
                kind == 7 and dynsym[idx][3] == 0 and dynsym[idx][1] & 15 == 2,
                "printf symbol linkage",
            )
            targets.append(target)
    need(len(targets) == 1, "missing or duplicate printf relocation")
    target = targets[0]
    mapped(target, 8, writable=True)
    plt = by_name[b".plt"]
    need(plt[2] & 4 and plt[5] % 16 == 0 and plt[5] >= 32, "unsupported PLT")
    plt_offset = mapped(plt[3], plt[5], executable=True)
    need(plt_offset == plt[4], "PLT mapping")
    entries = []
    for pos in range(16, plt[5], 16):
        start = plt_offset + pos
        if image[start : start + 2] == b"\xff\x25":
            displacement = struct.unpack_from("<i", image, start + 2)[0]
            if plt[3] + pos + 6 + displacement == target:
                entries.append(plt[3] + pos)
    need(len(entries) == 1, "printf PLT entry")
    result["printf"] = entries[0]
    formats = []
    for va, size, _, offset, flags in loads:
        if flags & 4 and not flags & 2 and not flags & 1:
            data = image[offset : offset + size]
            for fmt in (b"%ld\n\0", b"%lld\n\0"):
                pos = data.find(fmt)
                while pos >= 0:
                    formats.append((va + pos, fmt))
                    pos = data.find(fmt, pos + 1)
    need(len(formats) == 1, "signed decimal format is absent or ambiguous")
    result["format"], result["format_bytes"] = formats[0]
    mapped(result["format"], len(result["format_bytes"]), readonly=True)
    return result
