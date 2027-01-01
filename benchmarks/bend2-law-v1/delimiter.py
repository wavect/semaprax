"""Compare every starting offset of a two-line buffer with Bend PR 2407."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import statistics
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
from packed_reads import NAMES, ORDERS, identity, require
from shared_fold import FLAGS

FIXTURES = Path(__file__).resolve().parent / "fixtures/delimiter-v1"
BEND = "fb12d83788db5ee99726d1d3b5990e0db023b526"
TREE = "1cb22367a6afcb4fb89853d947f508387747ddcac4c6a5d7510650b616e838bb"
PINS = {
    "scan.spx": "ce6f84073695dac714677c2611c60fa3337eedc54eb48093d5c95f04b2c62c5c",
    "scan.bend": "28c36df992c59323ad1c73b1b9d66aaddcd28ad4a47d1400e554028ddb8a710e",
}
ORIGINS = {"before": "scan.spx", "after": "scan.spx", "bend": "scan.bend"}


def expected():
    # Build both representations independently, then walk backwards once.
    data = (b"a" * 16384 + b"\n") * 2
    words = [1633771873] * 16384
    words[4096], words[8192] = 1633771786, 1633749601
    packed = b"".join(w.to_bytes(4, "little") for w in words)
    require(packed[: len(data)] == data, "fixture bytes differ")
    hit = total = len(data)
    for i in reversed(range(len(data))):
        if data[i] == 10:
            hit = i
        total += hit
    require(total < 2**32, "checksum wraps")
    return f"{total}\n"


def tree_hash(root):
    h = hashlib.sha256()
    for path in sorted(root.rglob("*")):
        require(not path.is_symlink(), "unexpected Bend symlink")
        if path.is_file():
            h.update(path.relative_to(root).as_posix().encode() + b"\0")
            h.update(hashlib.sha256(path.read_bytes()).digest())
    return h.hexdigest()


def check_search(before, after):
    # The owned-view str_contains helper is emitted beside string_find but
    # never called here. Account for its one-byte arm as well.
    include = b"#include <string.h>\n\n/* Two-way byte search"
    dispatch = b"""    if (m == 1) {
        const char *found = memchr(text + from, (unsigned char)pattern[0], (size_t)(n - from));
        return found == NULL ? UINT64_MAX : (uint64_t)(found - text);
    }
"""
    view = b"    if (needle.len == 1) return memchr(value.data, needle.data[0], (size_t)value.len) != NULL;\n"
    require(
        all(after.count(part) == 1 for part in (include, dispatch, view))
        and after.count(b"= spx_string_find_v1(spx_ctx,") == 1
        and after.replace(include, b"/* Two-way byte search")
        .replace(dispatch, b"")
        .replace(view, b"")
        == before,
        "unexpected emitter difference",
    )


def capture(args):
    root, bend, bun, emitter, before = [
        path.resolve(strict=True)
        for path in (args.scratch, args.bend, args.bun, args.emitter, args.before)
    ]
    require(root.is_dir() and not any(root.iterdir()), "fresh work directory required")
    clang = Path(shutil.which("clang") or "").absolute()
    require(clang.is_file(), "missing clang")
    env = dict(
        PATH=os.environ["PATH"],
        HOME=str(root),
        TMPDIR=str(root),
        XDG_CACHE_HOME=str(root),
        CLANG_MODULE_CACHE_PATH=str(root / "modules"),
        BUN_INSTALL_CACHE_DIR=str(root / "bun-cache"),
        BEND_NO_TELEMETRY="1",
        BENDRTS="--threads 1",
        GIT_OPTIONAL_LOCKS="0",
        LC_ALL="C",
    )
    if "SDKROOT" in os.environ:
        env["SDKROOT"] = os.environ["SDKROOT"]

    def run(*argv, quiet=True):
        proc = subprocess.run(
            argv,
            cwd=root,
            env=env,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=90,
        )
        require(
            proc.returncode == 0 and (not quiet or not proc.stderr),
            f"{argv[0]} failed: {proc.stderr[:600]!r} {proc.stdout[:200]!r}",
        )
        return proc.stdout

    def authenticate():
        require(tree_hash(bend / "bend2") == TREE, "unexpected Bend sources")
        for name, pin in PINS.items():
            require(identity(FIXTURES / name)["sha256"] == pin, "fixture drift")
        return dict(
            clang=identity(clang),
            bun=identity(bun),
            emitter=identity(emitter),
            before=identity(before),
            runner=identity(Path(__file__)),
        )

    tools = authenticate()
    for name in PINS:
        (root / name).write_bytes((FIXTURES / name).read_bytes())
    run(
        bun,
        "--no-install",
        bend / "bend2/main.ts",
        "scan.bend",
        "-o",
        "bend.c",
        quiet=False,
    )
    units = {
        name: run(program, "scan.spx")
        for name, program in (("before", before), ("after", emitter))
    }
    check_search(units["before"], units["after"])
    bend_c = (root / "bend.c").read_bytes()
    require(
        sys.byteorder == "little"
        and bend_c.count(b"= blk_find(e.mem,") == 1
        and b"memchr((u8*)p + i, b, end - i)" in bend_c,
        "missing Bend byte search",
    )
    for name, c in units.items():
        (root / (name + ".c")).write_bytes(c)

    def arm(name):
        return dict(
            source=identity(root / ORIGINS[name]),
            translation_unit=identity(root / (name + ".c")),
            binary=identity(root / name),
        )

    arms = {}
    for name in NAMES:
        run(clang, *FLAGS, name + ".c", "-o", name)
        arms[name] = arm(name)
    answer = expected()
    samples = []
    for block, order in enumerate(ORDERS, -1):
        for name in order:
            start = time.perf_counter_ns()
            output = run(root / name)
            elapsed = time.perf_counter_ns() - start
            require(output == answer.encode(), f"wrong output: {name} {output[:80]!r}")
            samples.append(
                dict(arm=name, block=block, elapsed_ns=elapsed, stdout=output.decode())
            )
    for name in NAMES:
        require(
            arms[name] == arm(name)
            and arms[name]["source"] == identity(FIXTURES / ORIGINS[name]),
            "artifact drift",
        )
        arms[name]["median_ns"] = statistics.median(
            x["elapsed_ns"] for x in samples if x["arm"] == name and x["block"] >= 0
        )
    require(tools == authenticate(), "tool drift")
    return dict(
        schema="semaprax.delimiter.native.v1",
        authority=False,
        bend_tree=TREE,
        bend_revision=BEND,
        tools=tools,
        system=platform.system(),
        machine=platform.machine(),
        clang=run(clang, "--version").decode().splitlines()[0],
        flags=FLAGS,
        bend_threads=1,
        answer=answer,
        arms=arms,
        samples=samples,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("scratch", "bend", "bun", "emitter", "before"):
        parser.add_argument("--" + name, type=Path, required=True)
    try:
        print(
            json.dumps(
                capture(parser.parse_args()), sort_keys=True, separators=(",", ":")
            )
        )
    except (ValueError, OSError, subprocess.SubprocessError) as error:
        sys.exit(str(error))
