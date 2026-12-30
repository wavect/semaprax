"""Measure both languages with two ordered steps, using the original offline tools."""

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
from reachable_pair import BEND, FIXTURES, ORDER, identity, oracle, require

HISTORY = HERE / "evidence/countdown-v1.json"
ORIGINAL = HERE / "evidence/reachable-pair-v1.json"
PINS = (
    "fecc27b11b694e400c4abad69ed13d7657026520711be5a1cce452a0dc9c7121",
    "402438abcf3cbd3a4bfdfd70b8687b2f4ec389da687470e38920ddd6c76c8ca7",
)
BEFORE = b"      walk(rest, step(U32.from_nat(rest), acc, rare), rare)"
AFTER = b"""      match rest:
        case 0n:
          step(0, acc, rare)
        case 1n+(+tail):
          first = step((U32.from_nat(tail) + 1 : U32), acc, rare)
          walk(tail, step(U32.from_nat(tail), first, rare), rare)"""


def capture(args):
    root, archive, bend, bun = (
        p.resolve(strict=True)
        for p in (args.scratch, args.countdown, args.bend, args.bun)
    )
    require(root.is_dir() and not any(root.iterdir()), "fresh work directory required")
    require(
        tuple(identity(p)["sha256"] for p in (HISTORY, ORIGINAL)) == PINS,
        "receipt drift",
    )
    history = json.loads(HISTORY.read_bytes())
    original = json.loads(ORIGINAL.read_bytes())
    require(
        (platform.system(), platform.release(), platform.machine())
        == (history["os"], history["release"], history["target"]),
        "machine mismatch",
    )
    clang = Path(shutil.which("clang") or "").absolute()
    env = dict(
        PATH=os.environ["PATH"],
        HOME=str(root),
        TMPDIR=str(root),
        XDG_CACHE_HOME=str(root),
        BUN_INSTALL_CACHE_DIR=str(root / "bun-cache"),
        BENDRTS=history["bendrts"],
        BEND_NO_TELEMETRY="1",
        GIT_OPTIONAL_LOCKS="0",
        CLANG_MODULE_CACHE_PATH=str(root / "modules"),
        LC_ALL="C",
    )

    def command(argv):
        p = subprocess.run(
            argv,
            cwd=root,
            env=env,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=90,
        )
        require(
            p.returncode == 0,
            f"{argv[0]} failed: {p.stderr[:600]!r} {p.stdout[:350]!r}",
        )
        return p

    def authenticate():
        require(
            identity(bun) == original["tools"]["bun"]
            and identity(clang) == history["tools"]["clang"],
            "tool identity drift",
        )
        require(
            command(["git", "-C", bend, "rev-parse", "HEAD"]).stdout.decode().strip()
            == BEND
            == history["bend_revision"]
            and not command(
                [
                    "git",
                    "-C",
                    bend,
                    "status",
                    "--porcelain",
                    "--untracked-files=all",
                    "--",
                    "bend2",
                ]
            ).stdout,
            "Bend checkout drift",
        )

    authenticate()
    require(
        command([clang, "--version"]).stdout.decode().splitlines()[:2]
        == history["clang"]
        and command([bun, "--version"]).stdout.decode().strip() == original["bun"],
        "tool version drift",
    )
    expected = oracle()
    require(expected.decode() == history["expected"], "oracle drift")
    records, binaries, probes, samples = {}, [], [], []
    for i, shape in enumerate(("plain", "pair")):
        name = shape + "-two.spx"
        row = history["arms"][name]
        require(
            identity(FIXTURES / name) == identity(archive / name) == row["source"]
            and identity(archive / f"arm{i}.c") == row["translation_unit"]
            and identity(archive / f"arm{i}") == row["binary"],
            "SEMAPRAX archive drift",
        )
        records[name] = {k: v for k, v in row.items() if k != "median_ns"}
        binaries.append(archive / f"arm{i}")

    runner = [bun, "--no-install", bend / "bend2/main.ts"]
    for i, shape in enumerate(("plain", "pair"), 2):
        name = shape + "-two.bend"
        before = FIXTURES / (shape + ".bend")
        source = (FIXTURES / name).read_bytes()
        require(
            identity(before) == history["arms"][before.name]["source"]
            and before.read_bytes().count(BEFORE) == 1
            and before.read_bytes().replace(BEFORE, AFTER) == source,
            "Bend loop edit drift",
        )
        (root / name).write_bytes(source)
        if shape == "plain":
            for count in (0, 1, 7):
                acc = 1
                for n in reversed(range(count)):
                    acc = (31 * acc + n) % (1 << 32)
                probe = root / "tail.bend"
                probe.write_bytes(source.replace(b"12000000n", f"{count}n".encode()))
                check = command([*runner, probe.name])
                require(
                    check.stdout == f"{acc}\n".encode() and not check.stderr,
                    "tail probe failed",
                )
                probes.append(dict(count=count, result=acc))
        unit, output = f"arm{i}.c", f"arm{i}"
        build = command([*runner, name, "-o", unit])
        flags = ["-std=c11", "-O3", unit, "-lpthread", "-lm", "-o", output]
        normalized = [*flags[:2], "<unit.c>", *flags[3:-1], "<output>"]
        require(
            normalized == history["arms"][before.name]["clang_argv"],
            "changed build flags",
        )
        command([clang, *flags])
        records[name] = dict(
            source=identity(root / name),
            binary=identity(root / output),
            translation_unit=identity(root / unit),
            clang_argv=normalized,
            argv=["bun", "--no-install", "bend2/main.ts", name, "-o", unit],
            build_stderr_bytes=len(build.stderr),
        )
        binaries.append(root / output)
    names = list(records)
    for block, order in enumerate([range(4), *ORDER, *ORDER], -1):
        for index in order:
            start = time.perf_counter_ns()
            proc = command([binaries[index]])
            elapsed = time.perf_counter_ns() - start
            require(proc.stdout == expected and not proc.stderr, "wrong process output")
            samples.append(
                dict(
                    block=block,
                    arm=names[index],
                    ns=elapsed,
                    stdout=proc.stdout.decode(),
                )
            )
    for i, (name, row) in enumerate(records.items()):
        directory = binaries[i].parent
        require(
            identity(FIXTURES / name) == identity(directory / name) == row["source"]
            and identity(directory / f"arm{i}.c") == row["translation_unit"]
            and identity(binaries[i]) == row["binary"],
            "artifact drift",
        )
        row["median_ns"] = statistics.median(
            s["ns"] for s in samples if s["arm"] == name and s["block"] >= 0
        )
    authenticate()
    return dict(
        schema="semaprax.two-step.native.v1",
        authority=False,
        countdown=identity(HISTORY),
        original=identity(ORIGINAL),
        bend_revision=BEND,
        tools=dict(history["tools"], bun=identity(bun)),
        bendrts=env["BENDRTS"],
        probes=probes,
        arms=records,
        samples=samples,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("scratch", "countdown", "bend", "bun"):
        parser.add_argument("--" + key, type=Path, required=True)
    try:
        print(
            json.dumps(
                capture(parser.parse_args()), sort_keys=True, separators=(",", ":")
            )
        )
    except (ValueError, OSError, subprocess.SubprocessError) as exc:
        sys.exit(str(exc))
