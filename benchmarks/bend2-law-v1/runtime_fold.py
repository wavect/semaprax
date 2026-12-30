"""Compare runtime-length affine loops with an older emitter and pinned Bend."""

import argparse
from functools import cache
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
from reachable_pair import BEND, identity, require
from shared_fold import FLAGS
from packed_reads import NAMES, ORDERS

HERE = Path(__file__).resolve().parent
FIXTURES = HERE / "fixtures/runtime-fold-v1"
PINS = {
    "run.spx": "3ad6202342b997f660d8b13ea151816923cbbac5baf15ced1ebb0e5eae878582",
    "run.bend": "51b28ffc248ffae2348f95587773d30cf7e72d19a4f44590f8d6f9ba675d2132",
}
ORIGINS = {"before": "run.spx", "after": "run.spx", "bend": "run.bend"}


@cache
def expected():
    # Direct iteration, independent of the emitter's coefficient arithmetic.
    # All products plus remaining counts fit even a 32-bit unsigned word.
    def fold(x, count):
        for i in reversed(range(count)):
            x = (31 * x + i) % 1_000_003
        return x

    a, b = fold(1, 9_000_001), fold(17, 700_007)
    return str(fold(a, 5_000_003 + b)) + "\n"


def probe(run, root, clang, old, new, fixed):
    # Strip exactly one shortcut and require identical surrounding C.
    marker = b"    /* runtime affine countdown */\n"
    require(new.count(marker) == 1, "expected one shortcut")
    prefix, added = new.split(marker)
    guard, body = added.split(b") {\n", 1)
    end = added.find(b"\n    }\n")
    require(
        end >= 0
        and prefix + added[end + len(b"\n    }\n") :] == old
        and guard.startswith(b"    if (spx_ctx->trace == NULL"),
        "unexpected change outside the shortcut",
    )
    unit = root / "instrumented.c"
    unit.write_bytes(prefix + marker + guard + b") {\n        ++hits;\n" + body)
    defines = ["-DSPX_FIXED_INCREMENT"] if fixed else []
    run(clang, *FLAGS, *defines, "check.c", "-o", "check")
    require(not run(root / "check"), "unexpected probe output")
    return dict(unit=identity(unit), binary=identity(root / "check"))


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
        require(
            run("git", "-C", bend, "rev-parse", "HEAD").decode().strip() == BEND
            and not run(
                "git",
                "-C",
                bend,
                "status",
                "--porcelain",
                "--untracked-files=all",
                "--",
                "bend2",
            ),
            "unexpected Bend checkout",
        )
        for name, pin in PINS.items():
            require(identity(FIXTURES / name)["sha256"] == pin, "fixture drift")
        return dict(
            clang=identity(clang),
            bun=identity(bun),
            emitter=identity(emitter),
            before=identity(before),
            runner=identity(Path(__file__)),
            harness=identity(HERE / "runtime_fold.c"),
        )

    tools = authenticate()
    for name in PINS:
        (root / name).write_bytes((FIXTURES / name).read_bytes())
    run(
        bun,
        "--no-install",
        bend / "bend2/main.ts",
        "run.bend",
        "-o",
        "bend.c",
        quiet=False,
    )
    units = {
        name: run(program, "run.spx")
        for name, program in (("before", before), ("after", emitter))
    }
    for name, c in units.items():
        (root / (name + ".c")).write_bytes(c)
    (root / "check.c").write_bytes((HERE / "runtime_fold.c").read_bytes())
    probes = {
        "descending": probe(run, root, clang, units["before"], units["after"], False)
    }
    fixed = (root / "run.spx").read_bytes().replace(b"+ count)", b"+ 17)")
    require(fixed != (root / "run.spx").read_bytes(), "missing counter")
    (root / "fixed.spx").write_bytes(fixed)
    probes["fixed"] = probe(
        run, root, clang, run(before, "fixed.spx"), run(emitter, "fixed.spx"), True
    )
    require(identity(root / "check.c") == tools["harness"], "harness drift")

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
        schema="semaprax.runtime-fold.native.v1",
        authority=False,
        probes=probes,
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
