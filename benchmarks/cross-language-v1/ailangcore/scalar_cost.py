"""Measure actual scalar binding invocations in fresh processes vs one batch."""

import argparse
import json
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
import execution as e  # noqa: E402

s = e.s
CLI = e.ROOT / "scripts/target_review/scalar_batch.mjs"
ARGS = (0, 1, 7, 16, 31, 32, 63, 64, 100, 128, 200, 254)
ROUTES = ("separate", "batch")
ROUNDS = 6


def exchanges(route, pkg):
    e.require(route in ROUTES, "unknown route")
    groups = [ARGS] if route == "batch" else [(n,) for n in ARGS]
    for group in groups:
        request = s.encode(["lib.down", [[str(i)] for i in group]])
        # Match the generated wire exactly, including property order and LF.
        result = dict(
            schema="semaprax.scalar-batch.v1",
            request="sha256:" + s.digest(request),
            package="sha256:" + pkg,
            results=[str(sum(range(n + 1))) for n in group],
        )
        yield request, json.dumps(result, separators=(",", ":")).encode() + b"\n"


def traffic(route, pkg):
    enc = {name: s.tiktoken.get_encoding(name) for name in s.ENCODINGS}
    wires = list(exchanges(route, pkg))
    result = {"processes": len(wires)}
    for index, name in enumerate(("requests", "replies")):
        costs = [s.costs(pair[index], enc) for pair in wires]
        result[name] = {k: sum(c[k] for c in costs) for k in costs[0]}
    return result


def stats(samples):
    e.require(len(samples) == ROUNDS * 2, "missing trials")
    totals = {key: [] for key in ROUTES}
    for i, trial in enumerate(samples):
        key = ROUTES[(i % 2) ^ ((i // 2) % 2)]
        e.require(trial["route"] == key, "trial order")
        values = trial["ns"]
        e.require(
            len(values) == (1 if key == "batch" else len(ARGS))
            and all(type(ns) is int and 0 < ns < 30_000_000_000 for ns in values),
            "invalid times",
        )
        totals[key].append(sum(values))
    result = {}
    for route, xs in totals.items():
        median = statistics.median(xs)
        result[route] = dict(
            medianNs=median, madNs=statistics.median(abs(x - median) for x in xs)
        )
    return result


def pins(a):
    return {
        key: s.pin(p)
        for key, p in dict(
            compiler=a.compiler,
            node=a.node,
            cli=CLI,
            source=e.PROOF,
            driver=Path(__file__),
            execution=e.HERE / "execution.py",
            study=e.HERE / "study.py",
        ).items()
    }


def measure(a, work):
    tools = pins(a)
    out = work / "pkg"
    e.observation(
        [
            a.compiler,
            "build",
            e.PROOF,
            "--target",
            "web",
            "--export",
            "lib.down",
            "-o",
            "pkg",
        ],
        work,
        0,
        "built web package pkg\n",
    )
    manifest = out / "semaprax.scalar-exports.json"
    pkg = s.pin(manifest)

    def trial(route):
        elapsed = []
        for request, reply in exchanges(route, pkg):
            start = time.perf_counter_ns()
            p = subprocess.run(
                [a.node, CLI, out],
                input=request,
                capture_output=True,
                timeout=30,
                cwd=work,
                env={
                    "HOME": str(work),
                    "TMPDIR": str(work),
                    "PATH": "/usr/bin:/bin",
                    "LC_ALL": "C",
                },
            )
            elapsed.append(time.perf_counter_ns() - start)
            e.require(
                (p.returncode, p.stdout, p.stderr) == (0, reply, b""),
                ("wrong result", p.stdout[:280], p.stderr[:120]),
            )
        return dict(route=route, ns=elapsed)

    for route in ROUTES:
        trial(route)
    samples = [
        trial(route)
        for i in range(ROUNDS)
        for route in (ROUTES if i % 2 == 0 else ROUTES[::-1])
    ]
    e.require(pins(a) == tools and s.pin(manifest) == pkg, "input drift")
    return dict(
        schema="semaprax.ailangcore-scalar-cost.v1",
        tools=tools,
        package=pkg,
        arguments=ARGS,
        traffic={k: traffic(k, pkg) for k in ROUTES},
        samples=samples,
        stats=stats(samples),
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for flag in ("node", "compiler", "scratch"):
        parser.add_argument("--" + flag, type=Path, required=True)
    args = parser.parse_args()
    e.require(
        all(p.is_absolute() for p in vars(args).values()), "absolute paths required"
    )
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        sys.stdout.buffer.write(s.encode(measure(args, Path(dest))) + b"\n")
