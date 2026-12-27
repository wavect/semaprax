"""Re-time four authenticated local executables alongside two new mask builds.

Run offline with a trusted prior run directory and an empty scratch directory.
Only SEMAPRAX is invoked for compilation. See REACHABLE-MASK.md.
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

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from reachable_pair import ARMS, FIXTURES, WRAPPER, identity, oracle, require

RECEIPT = HERE / "evidence" / "reachable-pair-v1.json"
PIN = "402438abcf3cbd3a4bfdfd70b8687b2f4ec389da687470e38920ddd6c76c8ca7"
NAMES = (*ARMS, "plain-mask.spx", "pair-mask.spx")
# Adjacent increments 1,4,3,2,5 modulo six. Rotating labels visits every
# directed adjacency exactly once within blocks and every position per arm.
ORDER = tuple(tuple((i + k) % 6 for i in (0, 1, 5, 2, 4, 3)) for k in range(6))


def capture(args):
    prior, root, spx = (p.resolve(strict=True) for p in (args.prior, args.scratch, args.semaprax))
    require(not any(root.iterdir()) and prior not in root.parents, "need separate empty scratch")
    raw = RECEIPT.read_bytes()
    require(hashlib.sha256(raw).hexdigest() == PIN, "archived receipt drift")
    old = json.loads(raw)
    clang = Path(shutil.which("clang") or "").absolute()
    tools = {"semaprax": spx, "clang": clang}
    arms = {}
    paths = {}

    def verify():
        for key, path in tools.items():
            require(identity(path) == old["tools"][key], f"{key} drift")
        for name, row in arms.items():
            for kind, path in paths[name].items():
                require(not path.is_symlink() and path.is_file() and identity(path) == row[kind],
                        f"{name}: {kind} drift")
            require(identity(FIXTURES / name) == row["source"], f"{name}: fixture drift")

    for i, name in enumerate(ARMS):
        row = dict(old["arms"][name])
        del row["median_ns"]
        arms[name] = dict(row, reused=True)
        paths[name] = dict(source=prior / name, binary=prior / f"arm{i}",
                           translation_unit=prior / f"arm{i}.c")
    verify()
    require((platform.machine(), platform.system(), platform.release()) ==
            (old["target"], old["os"], old["release"]), "host drift")
    expected = oracle()
    require(expected == old["expected"].encode(), "oracle drift")

    wrapper = root / "clang"
    wrapper.write_text(WRAPPER)
    wrapper.chmod(0o700)
    env = dict(PATH=str(root) + os.pathsep + os.environ["PATH"], HOME=str(root),
               TMPDIR=str(root), XDG_CACHE_HOME=str(root), BUN_INSTALL_CACHE_DIR=str(root / "bun-cache"),
               GIT_OPTIONAL_LOCKS="0", BEND_NO_TELEMETRY="1", BENDRTS=old["bendrts"],
               REAL_CLANG=str(clang), CLANG_MODULE_CACHE_PATH=str(root / "modules"), LC_ALL="C")

    def command(argv, *, observe=None, timeout=90):
        proc = subprocess.run(argv, cwd=root, env=env if not observe else dict(env, OBSERVE=observe),
                              stdin=subprocess.DEVNULL, capture_output=True, timeout=timeout)
        require(proc.returncode == 0, f"{argv[0]} returned {proc.returncode}: {proc.stderr[:700]!r}")
        return proc

    require(command([clang, "--version"]).stdout.decode().splitlines()[:2] == old["clang"],
            "clang target drift")
    for i, name in enumerate(NAMES[4:], 4):
        base = ARMS[i - 4]
        before = (FIXTURES / base).read_bytes()
        after = (FIXTURES / name).read_bytes()
        require(before.count(b"% 4294967296") == 1 and
                before.replace(b"% 4294967296", b"& 4294967295") == after, f"{name}: edit drift")
        # Retain even the basename of the compiler input in the fresh directory.
        source = root / base
        source.write_bytes(after)
        binary = root / f"arm{i}"
        argv = [*arms[base]["argv"][:-1], binary.name]
        build = command([spx, *argv[1:]], observe=str(binary))
        flags = binary.with_suffix(".flags").read_text().splitlines()
        require(len(flags) >= 3 and flags[-2] == "-o" and flags[-3].endswith(".c"),
                "unexpected clang command")
        recorded = flags[:-3] + ["<unit.c>", "-o", "<output>"]
        require(recorded == arms[base]["clang_argv"], f"{name}: flags drift")
        paths[name] = dict(source=source, translation_unit=binary.with_suffix(".c"), binary=binary)
        arms[name] = dict(reused=False, argv=argv, clang_argv=recorded,
                          build_stderr_bytes=len(build.stderr),
                          **{k: identity(p) for k, p in paths[name].items()})
    verify()

    samples = []

    def sample(i, block):
        name = NAMES[i]
        binary = paths[name]["binary"]
        start = time.perf_counter_ns()
        process = command([binary], timeout=15)
        elapsed = time.perf_counter_ns() - start
        require(process.stdout == expected and not process.stderr,
                f"{name}: {process.stdout[:120]!r} {process.stderr[:120]!r}")
        samples.append(dict(arm=name, block=block, ns=elapsed, stdout=process.stdout.decode(),
                            stdout_sha256=hashlib.sha256(process.stdout).hexdigest(),
                            stderr_bytes=len(process.stderr), status=process.returncode))

    for i in range(6):
        sample(i, "warmup")
    for block, order in enumerate(ORDER):
        for i in order:
            sample(i, block)
    verify()
    for name, row in arms.items():
        row["median_ns"] = statistics.median(s["ns"] for s in samples
                                             if s["arm"] == name and s["block"] != "warmup")
    inherited = ("bend_revision", "supplied_semaprax_revision", "target", "os", "release",
                 "bendrts", "clang", "expected")
    return dict(schema="semaprax.reachable-mask.native.v1", authority=False, prior_sha256=PIN,
                tools={key: old["tools"][key] for key in tools}, arms=arms, samples=samples,
                **{key: old[key] for key in inherited})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("prior", "scratch", "semaprax"):
        parser.add_argument("--" + key, type=Path, required=True)
    try:
        print(json.dumps(capture(parser.parse_args()), indent=2, sort_keys=True))
    except (ValueError, OSError, subprocess.SubprocessError) as exc:
        sys.exit(str(exc))
