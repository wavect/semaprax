"""Measure two algorithm changes on the same local SEMAPRAX native toolchain."""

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

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from reachable_pair import WRAPPER, identity, oracle, require

RECEIPT = HERE / "evidence/word-comparison-v1.json"
PIN = "89c2fb4c594cdbb6d10d9b3d2064e1e06f12b180067bcae27f87c9449bdef113"
OLD_RANDOM = "e03c3b7cec97788240c4aaf8595e98ed6895f315d2805396b712e55488c99652"
STD = HERE.parents[1] / "std"
RANDOM_MAIN = b"""
@id("bench.main")
fn main() -> i64
{
    let mut state = 1;
    let mut left = 64;
    while left > 0 {
        state = advance(state, 100000);
        left = left - 1;
    }
    state
}
"""


def capture(args):
    root, spx, previous, prior = (
        p.resolve(strict=True)
        for p in (args.scratch, args.semaprax, args.previous, args.prior)
    )
    require(root.is_dir() and not any(root.iterdir()), "fresh work directory required")
    require(identity(previous)["sha256"] == OLD_RANDOM, "wrong old std.random")
    require(identity(RECEIPT)["sha256"] == PIN, "word receipt drift")
    receipt = json.loads(RECEIPT.read_bytes())
    clang = Path(shutil.which("clang") or "").absolute()
    tools = {"semaprax": identity(spx), "clang": identity(clang)}
    require(
        tools == receipt["tools"]
        and platform.machine() == receipt["target"]
        and platform.system() == receipt["os"]
        and platform.release() == receipt["release"],
        "need original toolchain and platform",
    )
    control = receipt["arms"]["plain-word.spx"]
    binary = prior / "arm2"
    require(
        identity(binary) == control["binary"]
        and identity(prior / "arm2.c") == control["translation_unit"]
        and identity(prior / "plain-word.spx") == control["source"],
        "archived control drift",
    )
    wrapper = root / "clang"
    wrapper.write_text(WRAPPER)
    wrapper.chmod(0o700)
    env = dict(
        PATH=str(root) + os.pathsep + os.environ["PATH"],
        HOME=str(root),
        TMPDIR=str(root),
        REAL_CLANG=str(clang),
        LC_ALL="C",
        CLANG_MODULE_CACHE_PATH=str(root / "modules"),
    )
    library = (STD / "num-overflow/src/overflow.spx").read_bytes()
    start = library.index(b'@id("std.num.overflow.wrapping_mul_add_u32")')
    end = library.index(b'@id("std.num.overflow.saturating_add")', start)
    affine = (
        b"module dispatch;\n\n"
        + library[start:end]
        + b'@id("dispatch.main") fn main() -> i64 { advance_affine_u32(1, 31, 11999999, -1, 12000000) }\n'
    )
    programs = {
        "affine": affine,
        "random-before": previous.read_bytes() + RANDOM_MAIN,
        "random-after": (STD / "random/src/random.spx").read_bytes() + RANDOM_MAIN,
    }
    arms = {"sequential": control}
    executables = {"sequential": binary}
    for name, data in programs.items():
        source = root / (name + ".spx")
        source.write_bytes(data)
        target = root / name
        argv = ["semaprax", "build", source.name, "--target", "native", "-o", name]
        proc = subprocess.run(
            [spx, *argv[1:]],
            cwd=root,
            env=dict(env, OBSERVE=str(target)),
            capture_output=True,
            timeout=90,
        )
        require(
            proc.returncode == 0 and not proc.stderr,
            f"build failed: {proc.stderr[:500]!r}",
        )
        flags = target.with_suffix(".flags").read_text().splitlines()
        require(
            flags[-2] == "-o"
            and flags[-3].endswith(".c")
            and flags[:-3] + ["<unit.c>", "-o", "<output>"] == control["clang_argv"],
            "unexpected native flags",
        )
        require(data == source.read_bytes(), "source drift")
        arms[name] = dict(
            source=identity(source),
            argv=argv,
            clang_argv=control["clang_argv"],
            translation_unit=identity(target.with_suffix(".c")),
            binary=identity(target),
        )
        executables[name] = target

    expected_word = oracle()
    expected_random = f"{pow(16807, 64 * 100000, 2147483647)}\n".encode()
    samples = []
    names = list(executables)
    for block in range(-1, 8):
        order = range(4) if block == -1 else [(block + i) % 4 for i in (0, 1, 3, 2)]
        for index in order:
            name = names[index]
            start = time.perf_counter_ns()
            proc = subprocess.run(
                [executables[name]],
                cwd=root,
                env=env,
                capture_output=True,
                stdin=subprocess.DEVNULL,
                timeout=15,
            )
            elapsed = time.perf_counter_ns() - start
            expected = expected_random if name.startswith("random-") else expected_word
            require(
                proc.returncode == 0 and not proc.stderr and proc.stdout == expected,
                f"{name} disagreed with oracle",
            )
            samples.append(
                dict(block=block, arm=name, ns=elapsed, stdout=proc.stdout.decode())
            )
    for name, path in executables.items():
        require(identity(path) == arms[name]["binary"], "binary drift")
        arms[name]["median_ns"] = statistics.median(
            s["ns"] for s in samples if s["arm"] == name and s["block"] >= 0
        )
    require(
        tools == {"semaprax": identity(spx), "clang": identity(clang)}, "tool drift"
    )
    return dict(
        schema="semaprax.advance.native.v1",
        authority=False,
        tools=tools,
        prior_receipt=identity(RECEIPT),
        arms=arms,
        samples=samples,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("scratch", "semaprax", "previous", "prior"):
        parser.add_argument("--" + key, type=Path, required=True)
    try:
        print(
            json.dumps(
                capture(parser.parse_args()), sort_keys=True, separators=(",", ":")
            )
        )
    except (ValueError, OSError, subprocess.SubprocessError) as exc:
        sys.exit(str(exc))
