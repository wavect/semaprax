"""Rebuild each workload pair at its largest scale and scan their entire disassembly."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import resource
import shutil
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bench  # noqa: E402

MAX_LISTING = 256 * 1024 * 1024
MAX_LINE = 64 * 1024
CHUNK = 32 * 1024
MNEMONICS = (
    "call",
    "callq",
    "bl",
    "blr",
    "idiv",
    "idivq",
    "sdiv",
    "udiv",
    "imul",
    "imulq",
    "mul",
)
# GNU/LLVM objdump uses a colon after the address and prints raw bytes.
OBJDUMP = re.compile(
    rb"^\s*[0-9a-fA-F]+:\s+(?:(?:[0-9a-fA-F]{2}\s+)+|[0-9a-fA-F]{8}\s+)([a-z][a-z0-9.]*)\b"
)
# otool -tvV uses a bare address, then an optional encoded ARM word.
OTOOL = re.compile(
    rb"^\s*[0-9a-fA-F]{8,16}\s+(?:(?:[0-9a-fA-F]{2}\s+)+|[0-9a-fA-F]{8}\s+)?([a-z][a-z0-9.]*)\b"
)
ADDRESS = re.compile(rb"^\s*[0-9a-fA-F]+:")
CONTINUATION = re.compile(rb"^\s*[0-9a-fA-F]+:\s+(?:[0-9a-fA-F]{2}\s*)+$")


def scan(stream, style):
    """Hash every byte and count opcode fields, refusing oversized or broken input."""
    bench.require(style in ("objdump", "otool"), "unknown listing format")
    digest = hashlib.sha256()
    count = {name: 0 for name in MNEMONICS}
    instructions = total = data_words = 0
    pending = b""
    pattern = OBJDUMP if style == "objdump" else OTOOL
    while True:
        chunk = stream.read(CHUNK)
        bench.require(type(chunk) is bytes and len(chunk) <= CHUNK, "invalid stream")
        if not chunk:
            break
        total += len(chunk)
        bench.require(total <= MAX_LISTING, "listing limit")
        digest.update(chunk)
        pending += chunk
        lines = pending.split(b"\n")
        pending = lines.pop()
        bench.require(len(pending) <= MAX_LINE, "line limit")
        for line in lines:
            bench.require(
                len(line) <= MAX_LINE and b"\x00" not in line, "malformed line"
            )
            match = pattern.match(line)
            if match:
                instructions += 1
                mnemonic = match.group(1).decode("ascii")
                if mnemonic in count:
                    count[mnemonic] += 1
            elif style == "objdump" and ADDRESS.match(line):
                bench.require(
                    CONTINUATION.fullmatch(line) is not None, "malformed instruction"
                )
            elif style == "otool" and re.fullmatch(
                rb"\s*[0-9a-fA-F]{8,16}\s+\.long\s+0x[0-9a-fA-F]{1,8}\s*", line
            ):
                # Mach-O text also contains literal words. Bind them in the
                # listing digest and count separately from instructions.
                data_words += 1
            elif style == "otool" and re.match(rb"^\s*[0-9a-fA-F]{8,16}\s+", line):
                bench.require(False, f"malformed instruction {line[:128]!r}")
    bench.require(not pending and instructions > 0, "truncated or empty listing")
    return {
        "sha256": "sha256:" + digest.hexdigest(),
        "bytes": total,
        "instructions": instructions,
        "literal_words": data_words,
        "mnemonics": count,
    }


def replay(args):
    names = ("compiler", "kodo", "kodoc", "runtime", "z3_library", "scratch")
    bench.require(
        all(getattr(args, n).is_absolute() for n in names), "absolute paths required"
    )
    bench.require(
        args.kodo.is_dir()
        and args.scratch.is_dir()
        and all(
            getattr(args, n).is_file()
            for n in ("compiler", "kodoc", "runtime", "z3_library")
        ),
        "missing tool",
    )
    tool_name = shutil.which("otool") or shutil.which("objdump")
    bench.require(tool_name is not None, "disassembler unavailable")
    tool = Path(tool_name).resolve()
    style = "otool" if tool.name == "otool" else "objdump"
    option = "-tvV" if style == "otool" else "-d"
    _, ko_gcd, _, gcd_identity = bench.inputs(args.kodo, "v008-gcd")
    _, ko_fib, _, fib_identity = bench.inputs(args.kodo, "v007-fibonacci")
    fixtures = {
        name: (bench.PARENT / path).read_bytes()
        for name, path in {
            "gcd": "v008.spx",
            "fib": "v007.spx",
            "sqrt": "v010.spx",
            "sqrt_alt": "scalar_alternatives/v010.spx",
        }.items()
    }
    tools = {
        n: bench.file_sha(getattr(args, n))
        for n in ("compiler", "kodoc", "runtime", "z3_library")
    }
    tools["disassembler"] = bench.file_sha(tool)
    tools["script"] = bench.file_sha(Path(__file__))
    tools["materializer"] = bench.file_sha(Path(bench.__file__))
    rows = []
    with tempfile.TemporaryDirectory(
        prefix="complete-listings-", dir=args.scratch
    ) as root:
        root = Path(root)
        for workload, arm_a, arm_b in bench.PAIRS:
            count = bench.scales(workload)[-1]
            for arm in (arm_a, arm_b):
                work = root / (workload + "-" + arm)
                work.mkdir()
                kodo = arm in ("kodo", "kodo_iterative")
                if kodo:
                    fixture = (
                        ko_gcd
                        if workload == "gcd"
                        else (
                            ko_fib
                            if workload == "fib_recursive"
                            else bench.iterative_kodo(ko_fib)
                        )
                    )
                    source = bench.kodo_source(fixture, workload, count)
                else:
                    source = bench.spx_source(
                        fixtures[
                            "sqrt_alt"
                            if arm == "semaprax_alternative"
                            else workload.removesuffix("_recursive")
                        ],
                        workload,
                        count,
                    )
                (work / ("program.ko" if kodo else "program.spx")).write_bytes(source)
                build = bench.build_args(arm)
                command = [getattr(args, build[0]), *build[1:]]
                result = (
                    bench.kodo_build(command, work, args, 90)
                    if kodo
                    else bench.run(
                        [str(x) for x in command], work, timeout=90, max_stdout=65536
                    )
                )
                binary = work / "app"
                bench.require(
                    result.status == 0 and binary.is_file() and not binary.is_symlink(),
                    "build failed",
                )
                output, _ = bench.observe([str(binary)], work, 30)
                expected = f"{bench.expected(workload, count)}\n".encode()
                bench.require(
                    output.status == 0
                    and output.stdout == expected
                    and output.size == len(expected),
                    "wrong output",
                )
                with (
                    tempfile.TemporaryFile(dir=work) as listing,
                    tempfile.TemporaryFile(dir=work) as errors,
                ):
                    proc = subprocess.run(
                        [str(tool), option, str(binary)],
                        cwd=work,
                        stdin=subprocess.DEVNULL,
                        stdout=listing,
                        stderr=errors,
                        timeout=30,
                        env={
                            "PATH": os.defpath,
                            "LC_ALL": "C",
                            "HOME": str(work),
                            "TMPDIR": str(work),
                        },
                        preexec_fn=lambda: resource.setrlimit(
                            resource.RLIMIT_FSIZE, (MAX_LISTING, MAX_LISTING)
                        ),
                    )
                    bench.require(
                        proc.returncode == 0
                        and errors.tell() <= 65536
                        and listing.tell() <= MAX_LISTING,
                        "disassembler failed",
                    )
                    listing.seek(0)
                    evidence = scan(listing, style)
                rows.append(
                    {
                        "workload": workload,
                        "arm": arm,
                        "iterations": count,
                        "source_sha256": bench.sha(source),
                        "binary_sha256": bench.file_sha(binary),
                        "output_sha256": bench.sha(output.stdout),
                        "checksum": bench.expected(workload, count),
                        "build": build,
                        "listing": evidence,
                    }
                )
    bench.require(len(rows) == 8 == 2 * len(bench.PAIRS), "incomplete workloads")
    bench.require(
        tools
        == {
            **{
                n: bench.file_sha(getattr(args, n))
                for n in ("compiler", "kodoc", "runtime", "z3_library")
            },
            "disassembler": bench.file_sha(tool),
            "script": bench.file_sha(Path(__file__)),
            "materializer": bench.file_sha(Path(bench.__file__)),
        },
        "tool drift",
    )
    return {
        "schema": "semaprax.kodo-complete-listings.v1",
        "authority": "none",
        "tools": tools,
        "upstream": [gcd_identity, fib_identity],
        "format": style,
        "option": option,
        "scope": "static counts across the disassembled sections of the binary",
        "rows": rows,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "kodo", "kodoc", "runtime", "z3-library", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    print(json.dumps(replay(parser.parse_args()), indent=2, sort_keys=True))
