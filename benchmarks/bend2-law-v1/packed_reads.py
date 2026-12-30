"""Compare checked little-endian reads on two SEMAPRAX emitters and pinned Bend."""

import argparse
import itertools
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

HERE = Path(__file__).resolve().parent
FIXTURES = HERE / "fixtures/packed-reads-v1"
PINS = {
    "decode.spx": "bb37d9294e25eca7de585486aa9374e83ff8881a38734bb0167d415811d5a1df",
    "decode.bend": "dfa31391d29737df3c804198bb7120221b04922e63f6533cb4600339dea3190c",
}
ORIGINS = {"before": "decode.spx", "after": "decode.spx", "bend": "decode.bend"}
NAMES = tuple(ORIGINS)
# One warm-up block, then each order once. Each arm occupies each slot twice.
ORDERS = (NAMES, *itertools.permutations(NAMES))


def expected():
    data = bytes((37 * i + 11) % 256 for i in range(32))

    # Offset and parity together repeat after 58 iterations. Sum complete
    # periods and a final partial period independently of the countdown.
    def term(i):
        start = i % 29
        return (
            int.from_bytes(data[start : start + (4 if i % 2 else 2)], "little") % 65521
        )

    rounds, tail = divmod(1_000_000, 58)
    total = (
        17 + rounds * sum(map(term, range(1, 59))) + sum(map(term, range(1, tail + 1)))
    )
    return f"{total % 1000003}\n"


def check_reduction(before, after):
    # Both emitters must generate exactly the same loads, checked sum and
    # fallback. Only the guard and one-subtraction arm may differ.
    original = b"        spx_status = spx_rt_usize_rem(spx_ctx, spx_internal_18, UINT64_C(1000003), &spx_internal_19);"
    guarded = b"""        if (spx_internal_18 < UINT64_C(2000006)) { /* spx_bounded_remainder */
            spx_internal_19 = spx_internal_18 >= UINT64_C(1000003) ? spx_internal_18 - UINT64_C(1000003) : spx_internal_18;
            spx_status = SPX_STATUS_SUCCESS;
        } else {
            spx_status = spx_rt_large_sum_rem(spx_ctx, spx_internal_18, UINT64_C(1000003), &spx_internal_19);
        }"""
    fallback = b"""static __attribute__((unused, cold, noinline)) spx_status_token spx_rt_large_sum_rem(
    struct spx_context *spx_ctx, uint64_t a, uint64_t b, uint64_t *result_out
) {
    return spx_rt_usize_rem(spx_ctx, a, b, result_out);
}
"""
    require(
        before.count(original) == 1
        and after.count(fallback) == 1
        and before.replace(original, guarded) == after.replace(fallback, b""),
        "unexpected difference outside the checksum reduction",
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
        )

    tools = authenticate()
    for name in PINS:
        (root / name).write_bytes((FIXTURES / name).read_bytes())
    run(
        bun,
        "--no-install",
        bend / "bend2/main.ts",
        "decode.bend",
        "-o",
        "bend.c",
        quiet=False,
    )
    units = {
        name: run(program, "decode.spx")
        for name, program in (("before", before), ("after", emitter))
    }
    if args.reduction:
        check_reduction(units["before"], units["after"])
    for name, c in units.items():
        require(c.count(b"spx_word_read_value |=") == 1, "missing scalar assembly")
        require(
            c.count(b"memcpy(&spx_word_read_value,")
            == (3 if args.reduction or name == "after" else 0),
            "load profile mismatch",
        )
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
        schema="semaprax.packed-reduction.native.v1"
        if args.reduction
        else "semaprax.packed-reads.native.v1",
        authority=False,
        **({"comparison": "same-loads-guarded-sum"} if args.reduction else {}),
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
    parser.add_argument(
        "--reduction",
        action="store_true",
        help="compare emitters with the same exact-width loads",
    )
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
