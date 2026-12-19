"""Inspect declared platform metadata of a thin 64-bit Mach-O file."""

import argparse
import hashlib
import json
from pathlib import Path
import struct
import sys

from artifact_reader import MAX_BYTES, Refusal, read_regular

SCHEMA = "semaprax.macho-platform.v1"
CPUS = {0x01000007: "x86_64", 0x0100000C: "arm64"}
PLATFORMS = {1: "macos", 2: "ios", 7: "ios-simulator"}


def require(condition, reason="malformed_macho"):
    if not condition:
        raise Refusal(reason)


def inspect(data, architecture, platform):
    require(architecture in CPUS.values() and platform in PLATFORMS.values(), "invalid_selection")
    require(len(data) <= MAX_BYTES, "artifact_limit")
    doc = {
        "schema": SCHEMA,
        "sha256": hashlib.sha256(data).hexdigest(),
        "expected_architecture": architecture,
        "expected_platform": platform,
        "scope": "declared_metadata_only",
        "runtime_compatibility": "unknown",
    }
    try:
        require(len(data) >= 32)
        require(data[:4] == b"\xcf\xfa\xed\xfe", "unsupported_format")
        _, cpu, subtype, kind, count, size, _, _ = struct.unpack_from("<8I", data)
        require(cpu in CPUS, "unsupported_architecture")
        require(kind in (2, 6, 8), "unsupported_filetype")
        require(count <= 4096 and size <= 1024 * 1024 and 32 + size <= len(data))
        end = 32 + size
        pos = 32
        build = None
        for _ in range(count):
            require(pos + 8 <= end)
            cmd, length = struct.unpack_from("<II", data, pos)
            require(length >= 8 and length % 8 == 0 and pos + length <= end)
            if cmd == 0x32:
                require(build is None, "duplicate_build_version")
                require(length >= 24)
                _, _, found, minimum, sdk, tools = struct.unpack_from("<6I", data, pos)
                require(length == 24 + tools * 8)
                require(found in PLATFORMS, "unsupported_platform")
                build = (found, minimum, sdk)
            pos += length
        require(pos == end)
        doc.update(architecture=CPUS[cpu], cpu_subtype=subtype)
        if build is None:
            return 1, dict(doc, decision="undeclared", platform=None, minimum_os=None, sdk=None)
        found, minimum, sdk = build

        def version(n):
            return f"{n >> 16}.{(n >> 8) & 255}.{n & 255}"

        matches = CPUS[cpu] == architecture and PLATFORMS[found] == platform
        return int(not matches), dict(
            doc,
            decision="matches" if matches else "mismatch",
            platform=PLATFORMS[found],
            minimum_os=version(minimum),
            sdk=version(sdk),
        )
    except Refusal as error:
        return 2, dict(doc, error=str(error))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("artifact", type=Path)
    parser.add_argument("--architecture", choices=sorted(CPUS.values()), required=True)
    parser.add_argument("--platform", choices=sorted(PLATFORMS.values()), required=True)
    args = parser.parse_args()
    try:
        status, doc = inspect(read_regular(args.artifact), args.architecture, args.platform)
    except (OSError, Refusal) as error:
        status, doc = (
            2,
            {"schema": SCHEMA, "error": str(error) if isinstance(error, Refusal) else "unreadable"},
        )
    print(json.dumps(doc, sort_keys=True, separators=(",", ":")))
    return status


if __name__ == "__main__":
    sys.exit(main())
