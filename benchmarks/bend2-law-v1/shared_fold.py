"""Balanced wide-residue comparison. Run trusted tools in an isolated offline runner."""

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
from parallel_fold import ARMS, BEND, ORDER, identity, require

HERE = Path(__file__).resolve().parent
FIXTURES = HERE / "fixtures/shared-fold-v1"
MODULUS = 8796093022151
COUNT = 12_000_000
FLAGS = ["-std=c11", "-O3", "-pthread", "-lm"]
PINS = {
    "plain.spx": "27383718e9ca71f7dc336024e9c4db1823d38ff6648d51a17f118b90f51f3311",
    "pair.spx": "320c6d2a20c4959d69cb964d62d95715d227017c884f786625afa429f2bf1915",
    "plain.bend": "ebd04dbbd9ff1aeadcc6b3e969b05d7183e6cc168962e07dd2cc68c8f64e4415",
    "pair.bend": "32c9565bc698560f9848f4c89a0196752079fc916a683bb468deb5850ce4ebb2",
}


@cache
def expected():
    # An iterative oracle independent of both compilers and the graph proof.
    require(
        max((MODULUS - 1) * 31 + COUNT - 1, (MODULUS - 1) * 4) < 1 << 48,
        "Bend Nat limit exceeded",
    )
    a, b = 1, 17
    for n in reversed(range(COUNT)):
        a, b = (31 * a + n) % MODULUS, (31 * b + n) % MODULUS
    answer = (3 * a + b) % MODULUS
    require(
        answer not in (a, b, (3 * a) % MODULUS, (3 * b + a) % MODULUS),
        "missing or exchanged leaf masked",
    )
    return f"{answer}\n"


def capture(args):
    root, bend, bun, emitter, compiler = [
        path.resolve(strict=True)
        for path in (args.scratch, args.bend, args.bun, args.emitter, args.compiler)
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
        BENDRTS="--threads 2",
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

    before = args.fixed_before.resolve(strict=True) if args.fixed_before else None
    fixtures, pins, oracle = FIXTURES, PINS, expected
    names, orders = ARMS, (*ORDER, *ORDER)
    origins = {name: name for name in ARMS}
    extra = {}
    if before:
        import fixed_fold

        fixtures = HERE / "fixtures/fixed-fold-v1"
        pins, oracle = fixed_fold.PINS, fixed_fold.expected
        require(
            fixed_fold.COUNT == COUNT and fixed_fold.MODULUS == MODULUS, "oracle drift"
        )
        origins.update({"old-plain.spx": "plain.spx", "old-pair.spx": "pair.spx"})
        names = tuple(origins)
        # Each program occupies every position once and directly follows
        # each other program once across the six timed blocks.
        orders = [tuple((i + j) % 6 for j in (0, 1, 5, 2, 4, 3)) for i in range(6)]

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
        for arm in ARMS:
            require(
                identity(fixtures / arm)["sha256"] == pins[arm], f"fixture drift: {arm}"
            )
        return dict(
            clang=identity(clang),
            bun=identity(bun),
            emitter=identity(emitter),
            compiler=identity(compiler),
            runner=identity(Path(__file__)),
            **(
                dict(before=identity(before), fixed=identity(Path(fixed_fold.__file__)))
                if before
                else {}
            ),
        )

    tools = authenticate()
    arms, proofs, samples = {}, {}, []
    # Emit before invoking clang. Keep every generated unit for inspection.
    for i, name in enumerate(ARMS):
        src, unit = root / name, root / f"arm{i}.c"
        src.write_bytes((fixtures / name).read_bytes())
        if name.endswith(".bend"):
            run(
                bun,
                "--no-install",
                bend / "bend2/main.ts",
                name,
                "-o",
                unit.name,
                quiet=False,
            )
        else:
            c = run(emitter, name)
            require(c.count(b"/* wide affine product */") == 1, "missing wide product")
            require(
                (b"spx_status = spx_scoped_pair(spx_ctx," in c) == (name == "pair.spx"),
                "schedule mismatch",
            )
            unit.write_bytes(c)
            proof = run(
                sys.executable,
                "-IB",
                HERE.parents[1] / "scripts/graph_review/prove_fold.py",
                "--compiler",
                compiler,
                "--root",
                "folds.fold",
                "--source",
                src,
                "--scratch",
                root,
            )
            report = proofs[name] = json.loads(proof)
            require(
                report["status"] == "proved"
                and report["input"]["source"] == "sha256:" + pins[name]
                and report["input"]["compiler"]
                == "sha256:" + tools["compiler"]["sha256"],
                "proof input drift",
            )
            terms = report["proof"]
            require(
                (int(terms["count"]), int(terms["modulus"]), int(terms["multiplier"]))
                == (COUNT, MODULUS, 31),
                "wrong proof shape",
            )
            if before:
                require(terms.get("increment") == "17", "wrong increment")
                old, probe = fixed_fold.baseline(
                    run, root, before, name, c, clang, FLAGS
                )
                if probe:
                    extra["probe"] = probe
                prior = root / f"arm{names.index('old-' + name)}.c"
                prior.write_bytes(old)
                arms["old-" + name] = dict(
                    source=identity(src), translation_unit=identity(prior)
                )
            else:
                require("increment" not in terms, "unexpected increment")
            for key, local in [("scale", "bits"), ("offset", "sum")]:
                require(
                    c.count(f"spx_affine_{local} = UINT64_C({terms[key]})".encode())
                    == 1,
                    "coefficient mismatch",
                )
        arms[name] = dict(source=identity(src), translation_unit=identity(unit))
    require(
        proofs["plain.spx"]["proof"] == proofs["pair.spx"]["proof"],
        "different worker proofs",
    )
    for i, name in enumerate(names):
        run(clang, *FLAGS, f"arm{i}.c", "-o", f"arm{i}")
        arms[name]["binary"] = identity(root / f"arm{i}")
    answer = oracle()
    for block, order in enumerate([range(len(names)), *orders], -1):
        for i in order:
            start = time.perf_counter_ns()
            output = run(root / f"arm{i}")
            elapsed = time.perf_counter_ns() - start
            require(
                output == answer.encode(), f"wrong output: {names[i]} {output[:80]!r}"
            )
            samples.append(
                dict(
                    arm=names[i],
                    block=block,
                    elapsed_ns=elapsed,
                    stdout=output.decode(),
                )
            )
    for i, name in enumerate(names):
        row = arms[name]
        require(
            row["source"]
            == identity(root / origins[name])
            == identity(fixtures / origins[name])
            and row["translation_unit"] == identity(root / f"arm{i}.c")
            and row["binary"] == identity(root / f"arm{i}"),
            "artifact drift",
        )
        row["median_ns"] = statistics.median(
            x["elapsed_ns"] for x in samples if x["arm"] == name and x["block"] >= 0
        )
    require(tools == authenticate(), "tool drift")
    return dict(
        schema="semaprax.fixed-fold.native.v1"
        if before
        else "semaprax.shared-fold.native.v1",
        **extra,
        authority=False,
        bend_revision=BEND,
        tools=tools,
        system=platform.system(),
        machine=platform.machine(),
        clang=run(clang, "--version").decode().splitlines()[0],
        flags=FLAGS,
        bend_threads=2,
        answer=answer,
        proofs=proofs,
        arms=arms,
        samples=samples,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument(
        "--fixed-before",
        type=Path,
        help="compare fixed increments with this earlier emitter and Bend",
    )
    for name in ("scratch", "bend", "bun", "emitter", "compiler"):
        parser.add_argument("--" + name, type=Path, required=True)
    try:
        print(
            json.dumps(
                capture(parser.parse_args()), sort_keys=True, separators=(",", ":")
            )
        )
    except (ValueError, OSError, subprocess.SubprocessError) as error:
        sys.exit(str(error))
