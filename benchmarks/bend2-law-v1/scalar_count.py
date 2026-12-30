"""Compare repeated Unicode scalar counts on a single mixed UTF-8 string."""

import argparse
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
from delimiter import BEND, TREE, tree_hash
from packed_reads import NAMES, ORDERS, identity, require
from shared_fold import FLAGS

FIXTURES = Path(__file__).resolve().parent / "fixtures/scalar-count-v1"
PINS = {
    "scan.spx": "3436a96b09ceb59625ca2e25f925c8f75ec9c6142d8ba46d4d5dfe9eb5a5d16e",
    "scan.bend": "4f641c8198895ca7896e28e28eaf02dd703d1652201fe37a3d31e0cc890312c7",
}
ORIGINS = {"before": "scan.spx", "after": "scan.spx", "bend": "scan.bend"}
HELPER = Path(__file__).resolve().parents[2] / "src/codegen/native_emit/text_count.c"


def expected():
    text = bytes.fromhex("61 c3 a9 e6 97 a5 f0 9f 99 82") * 4096
    require(len(text) == 40960, "unexpected byte length")
    return f"{len(text.decode('utf-8')) * 256}\n"


def check_counter(before, after):
    helper = HELPER.read_bytes()
    old = b"""    uint64_t length = spx_string_length_v10(value), count = UINT64_C(0);
    for (uint64_t offset = UINT64_C(0); offset < length; ++offset)
        if ((((const uint8_t *)value)[offset] & UINT8_C(0xc0)) != UINT8_C(0x80)) ++count;
"""
    new = b"    uint64_t count = spx_utf8_count_v1(value, spx_string_length_v10(value));\n"
    require(
        after.count(helper) == after.count(new) == before.count(old) == 1
        and after.count(b"= spx_string_len_chars(") == 1
        and after.replace(helper, b"").replace(new, old) == before,
        "unexpected change outside the scalar counter",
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
            helper=identity(HELPER),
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
    check_counter(units["before"], units["after"])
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
        schema="semaprax.scalar-count.native.v1",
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
