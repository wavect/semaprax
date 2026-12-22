"""Bounded extraction of a linked private probe from Mach-O."""

import struct
import subprocess


def require(ok, message):
    if not ok:
        raise ValueError(message)


def run(root, *args):
    return subprocess.check_output(args, cwd=root, timeout=30, text=True).strip()


def extract(root):
    # nm supplies symbol names and virtual addresses. Read the actual bytes
    # from the single file-backed executable __TEXT,__text section.
    symbols = []
    for line in run(root, "/usr/bin/nm", "-n", "probe").splitlines():
        fields = line.split()
        if len(fields) == 3 and fields[1] in ("t", "T"):
            symbols.append((fields[2], int(fields[0], 16)))
    (start,) = [addr for name, addr in symbols if name == "_select_probe"]
    (end,) = [addr for name, addr in symbols if name == "_main"]
    size = end - start
    require(0 < size <= 256 and not (start | end) & 3, "invalid symbol range")
    require(not any(start < a < end for _, a in symbols), "intervening symbol")
    data = (root / "probe").read_bytes()
    magic, cpu, _, kind, count, length, _, _ = struct.unpack_from("<8I", data)
    require(
        (magic, cpu, kind) == (0xFEEDFACF, 0x100000C, 2),
        "expected thin arm64 executable",
    )
    pos = 32
    require(pos + length <= len(data), "truncated commands")
    sections = []
    for _ in range(count):
        cmd, n = struct.unpack_from("<II", data, pos)
        require(n >= 8 and pos + n <= 32 + length, "bad load command")
        if cmd == 0x19:
            _, _, seg, vm, mem, fileoff, filesize, _, prot, num, _ = struct.unpack_from(
                "<II16sQQQQIIII", data, pos
            )
            require(n == 72 + 80 * num, "bad segment")
            if seg.rstrip(b"\0") == b"__TEXT":
                require(
                    prot == 5 and fileoff + filesize <= len(data) and filesize <= mem,
                    "invalid text mapping",
                )
                for i in range(num):
                    sect, owner, addr, span, offset = struct.unpack_from(
                        "<16s16sQQI", data, pos + 72 + 80 * i
                    )
                    if sect.rstrip(b"\0") == b"__text" and owner == seg:
                        require(
                            vm <= addr <= start < end <= addr + span <= vm + filesize,
                            "outside text",
                        )
                        require(offset == fileoff + addr - vm, "section mapping")
                        sections.append(offset + start - addr)
        pos += n
    require(pos == 32 + length, "command size")
    (offset,) = sections
    return list(struct.unpack_from(f"<{size // 4}I", data, offset))
