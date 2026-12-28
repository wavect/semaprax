"""One local, balanced native comparison of reachable but untaken forks (#3374).

Use trusted local compilers in an isolated offline runner with a fresh work
directory. Each completed build calls clang once. The wrapper only records the incoming
translation unit and argv, then execs the same compiler at its default flags.
"""
from __future__ import annotations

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

FIXTURES = Path(__file__).resolve().parent / "fixtures" / "reachable-pair-v1"
BEND = "6dda2093ab084e21529e1906b3d0e55b8b5ebe50"
ARMS = ("plain.spx", "pair.spx", "plain.bend", "pair.bend")
# Each column and row visits each program once. Each ordered pair occurs
# exactly once as adjacent programs within the four measured blocks.
ORDER = ((0, 1, 3, 2), (1, 2, 0, 3), (2, 3, 1, 0), (3, 0, 2, 1))
WRAPPER = r'''#!/bin/sh
set -eu
if [ "$1" != "--version" ]; then
  set -C
  printf '%s\n' "$@" > "$OBSERVE.flags"
  for arg do
    case "$arg" in
      *.c) cat "$arg" > "$OBSERVE.c" ;;
    esac
  done
fi
exec "$REAL_CLANG" "$@"
'''


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def oracle():
    # Keep only the low word after each step. No fork or recursive Nat.
    acc = 1
    for n in reversed(range(12_000_000)):
        acc = (31 * acc + n) & 0xFFFF_FFFF
    return f"{acc}\n".encode()


def identity(path):
    return dict(sha256=digest(path), size=path.stat().st_size)


def capture(args):
    root, spx, bun, bend = [p.resolve(strict=True) for p in
                            (args.scratch, args.semaprax, args.bun, args.bend)]
    require(not any(root.iterdir()), "fresh work directory required")
    require(len(args.revision) == 40 and all(c in "0123456789abcdef" for c in args.revision),
            "supply the full local SEMAPRAX build revision")
    clang = Path(shutil.which("clang") or "").absolute()
    require(clang.is_file(), "missing clang")
    wrapper = root / "clang"
    wrapper.write_text(WRAPPER)
    wrapper.chmod(0o700)
    env = dict(PATH=str(root) + os.pathsep + os.environ["PATH"], HOME=str(root),
               TMPDIR=str(root), XDG_CACHE_HOME=str(root), BUN_INSTALL_CACHE_DIR=str(root / "bun-cache"),
               GIT_OPTIONAL_LOCKS="0", BEND_NO_TELEMETRY="1", BENDRTS="--threads 2", REAL_CLANG=str(clang),
               CLANG_MODULE_CACHE_PATH=str(root / "modules"), LC_ALL="C")

    def command(argv, *, observe=None, timeout=90):
        proc = subprocess.run(argv, cwd=root, env=env if not observe else dict(env, OBSERVE=observe),
                              stdin=subprocess.DEVNULL, capture_output=True, timeout=timeout)
        require(proc.returncode == 0, f"{argv[0]} returned {proc.returncode}: {proc.stderr[:700]!r} {proc.stdout[:200]!r}")
        return proc

    def upstream():
        head = command(["git", "-C", bend, "rev-parse", "HEAD"]).stdout.decode().strip()
        require(head == BEND and not command(["git", "-C", bend, "status", "--porcelain",
                                             "--untracked-files=all", "--", "bend2"]).stdout,
                "Bend checkout drift")

    upstream()
    sources = {n: (FIXTURES / n).read_bytes() for n in ARMS}
    require(sources["pair.spx"].replace(b"let pair = parallel(low(n), high(n)); pair.left + pair.right",
                                        b"low(n) + high(n)") == sources["plain.spx"], "SPX control")
    require(sources["pair.bend"].replace(b"a b = low(n) high(n)", b"a = low(n)\n      b = high(n)")
            == sources["plain.bend"], "Bend control")
    expected = oracle()
    tools = {name: identity(path) for name, path in (("semaprax", spx), ("bun", bun), ("clang", clang))}
    result = dict(schema="semaprax.reachable-pair.native.v1", authority=False, tools=tools,
                  bend_revision=BEND, supplied_semaprax_revision=args.revision, target=platform.machine(),
                  os=platform.system(), release=platform.release(), bendrts=env["BENDRTS"],
                  clang=command([clang, "--version"]).stdout.decode().splitlines()[:2],
                  bun=command([bun, "--version"]).stdout.decode().strip(), expected=expected.decode(),
                  arms={}, samples=[])
    for i, name in enumerate(ARMS):
        (root / name).write_bytes(sources[name])
        executable = f"arm{i}"
        args0 = (["semaprax", "build", name, "--target", "native"] if i < 2 else
                 ["bun", "--no-install", "bend2/main.ts", name]) + ["-o", executable]
        argv = [spx, *args0[1:]] if i < 2 else [bun, "--no-install", bend / "bend2/main.ts", *args0[3:]]
        # Request the exact C translation unit on the Bend side, then use
        # its published CPU command. This keeps intermediate C and object
        # files under the supplied scratch root even on older Bun releases.
        if i >= 2:
            args0[-1] += ".c"
            argv[-1] = args0[-1]
            build = command(argv)
            flags = ["-std=c11", "-O3", args0[-1], "-lpthread", "-lm", "-o", executable]
            command([clang, *flags])
            recorded = [*flags[:2], "<unit.c>", *flags[3:-1], "<output>"]
        else:
            build = command(argv, observe=str(root / executable))
            flags = (root / (executable + ".flags")).read_text().splitlines()
            require(flags[-2] == "-o" and flags[-3].endswith(".c") and
                    ("-O2" if i < 2 else "-O3") in flags, "unrecognized compiler invocation")
            recorded = flags[:-3] + ["<unit.c>", "-o", "<output>"]
        require((root / name).read_bytes() == sources[name], "changed input")
        result["arms"][name] = dict(source=identity(root / name), argv=args0,
            clang_argv=recorded,
            translation_unit=identity(root / (executable + ".c")), binary=identity(root / executable),
            build_stderr_bytes=len(build.stderr))
    upstream()

    def sample(i, block):
        name = ARMS[i]
        binary = root / f"arm{i}"
        start = time.perf_counter_ns()
        process = command([binary], timeout=15)
        elapsed = time.perf_counter_ns() - start
        require(process.stdout == expected and not process.stderr,
                f"{name}: {process.stdout[:120]!r} {process.stderr[:120]!r}")
        result["samples"].append(dict(arm=name, block=block, ns=elapsed, stdout=process.stdout.decode()))

    for i in range(4):
        sample(i, "warmup")
    for block, order in enumerate(ORDER):
        for i in order:
            sample(i, block)
    for i, name in enumerate(ARMS):
        record = result["arms"][name]
        require(record["binary"] == identity(root / f"arm{i}") and
                record["source"] == identity(root / name), "artifact drift")
        record["median_ns"] = statistics.median(x["ns"] for x in result["samples"]
                                                if x["arm"] == name and x["block"] != "warmup")
    require(tools == {n: identity(p) for n, p in (("semaprax", spx), ("bun", bun), ("clang", clang))},
            "tool drift")
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("scratch", "semaprax", "bun", "bend"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--revision", required=True)
    try:
        print(json.dumps(capture(parser.parse_args()), indent=2, sort_keys=True))
    except (ValueError, OSError, subprocess.SubprocessError) as exc:
        sys.exit(str(exc))
