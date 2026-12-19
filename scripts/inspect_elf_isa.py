"""Read the x86-64 ISA level declared in one ELF's GNU property segment."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import stat
import struct
import sys

LEVELS = ("x86-64-baseline", "x86-64-v2", "x86-64-v3", "x86-64-v4")
SCHEMA = "semaprax.elf-isa.v1"
MAX_BYTES = 64 * 1024 * 1024
PT_GNU_PROPERTY = 0x6474E553
ISA_NEEDED = 0xC0008002


class Refusal(ValueError):
    pass


def require(condition, reason="malformed_elf"):
    if not condition:
        raise Refusal(reason)


def read_regular(path):
    flags = os.O_RDONLY | getattr(os, "O_NONBLOCK", 0) | getattr(os, "O_BINARY", 0)
    require(stat.S_ISREG(path.lstat().st_mode), "regular_file_required")
    with os.fdopen(os.open(path, flags | getattr(os, "O_NOFOLLOW", 0)), "rb") as f:
        info = os.fstat(f.fileno())
        require(stat.S_ISREG(info.st_mode), "regular_file_required")
        require(info.st_size <= MAX_BYTES, "artifact_limit")
        data = f.read(info.st_size + 1)
        require(len(data) == info.st_size, "artifact_changed")
        return data


def needed(data):
    require(len(data) <= MAX_BYTES, "artifact_limit")
    require(data[:7] == b"\x7fELF\x02\x01\x01", "unsupported_format")
    require(len(data) >= 64)
    kind, machine, version, _, phoff, _, _, size, stride, count = struct.unpack_from(
        "<HHIQQQIHHH", data, 16
    )
    require(machine == 62 and kind in (2, 3), "unsupported_target")
    require(version == 1 and size == 64 and stride == 56 and 0 < count <= 1024)
    require(phoff >= 64 and phoff % 8 == 0 and phoff + count * stride <= len(data))
    segment = None
    loadable = False
    for i in range(count):
        tag, _, start, _, _, length, memory, align = struct.unpack_from(
            "<IIQQQQQQ", data, phoff + i * stride
        )
        if tag == 1:
            require(length <= memory and start + length <= len(data))
            loadable |= length > 0
        if tag != PT_GNU_PROPERTY:
            continue
        require(segment is None, "duplicate_segment")
        require(16 <= length <= 65536 and start % 8 == 0 and align == 8)
        require(start + length <= len(data) and length <= memory)
        segment = data[start : start + length]
    require(loadable)
    if segment is None:
        return None
    namesz, descsz, note_type = struct.unpack_from("<III", segment)
    require(namesz == 4 and segment[12:16] == b"GNU\0" and note_type == 5)
    require(descsz > 0 and descsz % 8 == 0 and descsz + 16 == len(segment))
    pos, previous, mask = 16, -1, None
    while pos < len(segment):
        tag, length = struct.unpack_from("<II", segment, pos)
        require(tag > previous, "duplicate_or_unordered_property")
        previous = tag
        pos += 8
        end = pos + length
        pos = (end + 7) & ~7
        require(pos <= len(segment) and not any(segment[end:pos]))
        if tag == ISA_NEEDED:
            require(length == 4)
            mask = struct.unpack_from("<I", segment, end - 4)[0]
            require(0 < mask < 16, "unknown_isa_bits")
    return mask


def inspect(data, level):
    require(level in LEVELS, "unsupported_level")
    require(len(data) <= MAX_BYTES, "artifact_limit")
    doc = {
        "schema": SCHEMA,
        "sha256": hashlib.sha256(data).hexdigest(),
        "deployment": level,
        "scope": "gnu_property_only",
        "runtime_compatibility": "unknown",
    }
    try:
        mask = needed(data)
    except Refusal as error:
        return 2, dict(doc, error=str(error))
    if mask is None:
        return 1, dict(doc, decision="undeclared", needed=None, mask=None)
    highest = mask.bit_length() - 1
    conflict = highest > LEVELS.index(level)
    return int(conflict), dict(
        doc,
        decision="exceeds_level" if conflict else "within_declared_level",
        needed=LEVELS[highest],
        mask=mask,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("artifact", type=Path)
    parser.add_argument("--deployment", choices=LEVELS, required=True)
    args = parser.parse_args()
    try:
        status, doc = inspect(read_regular(args.artifact), args.deployment)
    except (OSError, Refusal) as error:
        status, doc = (
            2,
            {"schema": SCHEMA, "error": str(error) if isinstance(error, Refusal) else "unreadable"},
        )
    print(json.dumps(doc, sort_keys=True, separators=(",", ":")))
    return status


if __name__ == "__main__":
    sys.exit(main())
