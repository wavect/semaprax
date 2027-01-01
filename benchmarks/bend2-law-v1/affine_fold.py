"""Re-time the pinned fold archive beside a trusted local emitter, offline."""

import argparse
from itertools import permutations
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
import parallel_fold as bench
from parallel_fold import identity, require

PIN = "d2189c44789bc71b3e62e376ea9aaa5e5e0a6faf2d1cf0be78e94a1dcb5bcf4a"


def capture(args):
    root, archive, emitter = [
        p.resolve(strict=True) for p in (args.scratch, args.archive, args.emitter)
    ]
    require(root.is_dir() and not any(root.iterdir()), "fresh work directory required")
    receipt = HERE / "evidence/parallel-fold-v1.json"
    require(identity(receipt)["sha256"] == PIN, "baseline receipt drift")
    prior = json.loads(receipt.read_bytes())
    clang = Path(shutil.which("clang") or "").absolute()
    require(identity(clang) == prior["tools"]["clang"], "clang drift")
    env = dict(
        PATH=os.environ["PATH"],
        HOME=str(root),
        TMPDIR=str(root),
        XDG_CACHE_HOME=str(root),
        CLANG_MODULE_CACHE_PATH=str(root / "modules"),
        BENDRTS="--threads 2",
        BEND_NO_TELEMETRY="1",
        LC_ALL="C",
    )

    def command(argv):
        proc = subprocess.run(
            argv,
            cwd=root,
            env=env,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=90,
        )
        require(proc.returncode == 0, f"{argv[0]} failed: {proc.stderr[:800]!r}")
        return proc

    def authenticate():
        for i, name in enumerate(bench.ARMS):
            row = prior["arms"][name]
            for f, key in [
                (name, "source"),
                (f"arm{i}.c", "translation_unit"),
                (f"arm{i}", "binary"),
            ]:
                require(identity(archive / f) == row[key], f"archive drift: {f}")
            require(bench.flags(i) == row["clang_argv"], "unexpected build flags")
        return identity(emitter)

    trusted = authenticate()
    files = bench.sources()
    leaves, answer = bench.expected()
    builds = {}
    for i, name in enumerate(bench.ARMS[:2]):
        src, unit, exe = root / name, root / f"arm{i}.c", root / f"arm{i}"
        src.write_text(files[name])
        require(identity(src) == prior["arms"][name]["source"], "source drift")
        unit.write_bytes(command([emitter, name]).stdout)
        before, added = unit.read_bytes().split(b"    /* checked affine countdown */\n")
        _, after = added.split(b"    }\n", 1)
        require(
            before + after == (archive / unit.name).read_bytes(),
            "unexpected change outside fast path",
        )
        command([clang, *bench.flags(i)])
        builds[name] = dict(
            source=identity(src),
            translation_unit=identity(unit),
            binary=identity(exe),
            clang_argv=bench.flags(i),
        )

    # Keep instrumentation and assertions out of all the timed binaries.
    unit = (root / "arm1.c").read_text()
    marker = "        spx_local_1 = INT64_C(0);"
    require(unit.count(marker) == 1, "expected one fast path")
    (root / "instrumented.c").write_text(
        unit.replace(marker, "        ++fast_hits;\n" + marker)
    )
    probe = HERE / "affine_probe.c"
    (root / "check.c").write_bytes(probe.read_bytes())
    command([clang, *bench.flags(1)[:-3], "check.c", "-o", "check"])
    control = command([root / "check"])
    require(
        control.stdout.startswith(
            b"7 values, 3 overflows, right failure and left precedence passed"
        )
        and not control.stderr,
        "unexpected control result",
    )

    samples, results = [], {}
    for i, shape in enumerate(("serial", "parallel")):
        variants = dict(
            baseline=archive / f"arm{i}",
            specialized=root / f"arm{i}",
            bend=archive / f"arm{i + 2}",
        )
        for block, order in enumerate([tuple(variants), *permutations(variants)], -1):
            for variant in order:
                start = time.perf_counter_ns()
                proc = command([variants[variant]])
                elapsed = time.perf_counter_ns() - start
                require(proc.stdout == answer and not proc.stderr, "wrong result")
                samples.append(
                    dict(shape=shape, block=block, variant=variant, elapsed_ns=elapsed)
                )
        results[shape] = {}
        for variant in variants:
            times = [
                r["elapsed_ns"]
                for r in samples
                if r["block"] >= 0 and r["variant"] == variant and r["shape"] == shape
            ]
            results[shape][variant] = dict(
                median_ns=statistics.median(times), min_ns=min(times), max_ns=max(times)
            )
    require(trusted == authenticate() and files == bench.sources(), "input drift")
    return dict(
        schema="semaprax.affine-fold.native.v1",
        authority=False,
        baseline=identity(receipt),
        baseline_emitter=prior["emitter_revision"],
        bend_revision=prior["bend_revision"],
        bendrts=env["BENDRTS"],
        driver=identity(Path(__file__)),
        probe=identity(probe),
        controls=control.stdout.decode().strip(),
        emitter=trusted,
        emitter_revision=args.revision,
        machine=platform.machine(),
        os=platform.platform(),
        clang=identity(clang),
        leaves=leaves,
        expected=answer.decode(),
        builds=builds,
        results=results,
        samples=samples,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for key in ("scratch", "archive", "emitter"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument(
        "--revision", required=True, help="Local emitter source revision"
    )
    print(json.dumps(capture(parser.parse_args()), indent=2, sort_keys=True))
