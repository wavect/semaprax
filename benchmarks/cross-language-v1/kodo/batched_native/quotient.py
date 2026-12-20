"""Recheck the observed square-root regression with a carried quotient."""

import argparse
import itertools
import json
import math
from pathlib import Path
import statistics
import sys
import tempfile

HERE = Path(__file__).resolve().parent
PARENT = HERE.parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(PARENT / "scalar_alternatives"))
import bench  # noqa: E402
import boundaries as checks  # noqa: E402
from verify import require, file_sha, sha  # noqa: E402


def measure(compiler, node, scratch):
    require(scratch.is_absolute() and scratch.is_dir(), "scratch directory required")
    require(
        all(p.is_absolute() and p.is_file() for p in (compiler, node)),
        "absolute executables required",
    )
    tempfile.tempdir = str(scratch)
    paths = {
        "compiler": compiler,
        "node": node,
        "wasm_runner": checks.RUNNER,
        "script": Path(__file__),
        "benchmark": Path(bench.__file__),
        "boundary_checks": Path(checks.__file__),
    }
    identities = {k: file_sha(v) for k, v in paths.items()}
    files = {
        "original": PARENT / "v010.spx",
        "short": PARENT / "scalar_alternatives/v010.spx",
        "carried": HERE / "quotient.spx",
    }
    sources = {k: v.read_bytes() for k, v in files.items()}
    old = b"while value > n / value { value = (value + n / value) / 2;"
    new = b"let mut q = n / value; while value > q { value = (value + q) / 2; q = n / value;"
    fixture = sources["carried"]
    require(
        sources["short"].count(old) == 1
        and sources["short"].replace(old, new) == fixture,
        "unexpected changes outside loop",
    )
    counter = checks.TokenCounter()
    pins = [counter.identity(t) for t in checks.PINNED_TOKENIZERS]
    require(all(p["package_version"] == "0.12.0" for p in pins), "tokenizer version")
    costs = {k: checks.cost(counter, s) for k, s in sources.items()}
    probes = [(f"isqrt({n})", math.isqrt(n)) for n in checks.ROOTS]
    probes.extend((expr, None) for task, _, expr in checks.PROBES if task == "v010")
    cases = []
    events = []
    rows = []
    orders = list(itertools.permutations(sources))
    with tempfile.TemporaryDirectory(dir=scratch, prefix="carried-") as tmp:
        root = Path(tmp)
        for i, (expr, want) in enumerate(probes):
            source = (checks.source_for if want is not None else checks.probe_source)(
                fixture, expr
            )
            observation = checks.run_one(
                compiler, node, root / str(i), source, want, "v010.isqrt"
            )
            cases.append(
                dict(
                    expression=expr,
                    expected=None if want is None else str(want),
                    **observation,
                )
            )
        for count in (0, 250000):
            checksum = bench.expected("sqrt", count)
            programs = {}
            for name, base in sources.items():
                work = root / f"{name}-{count}"
                work.mkdir()
                source = bench.spx_source(base, "sqrt", count)
                (work / "program.spx").write_bytes(source)
                binary = work / "app"
                build = bench.build_args("semaprax")
                checks.run_ok([str(compiler), *build[1:]], work, timeout=90)
                row = dict(
                    name=name,
                    iterations=count,
                    build=build,
                    source_sha256=sha(source),
                    binary_sha256=file_sha(binary),
                    checksum=checksum,
                    samples_ns=[],
                )
                programs[name] = (work, binary, source, row)
                rows.append(row)
            for turn in range(31):
                for name in orders[(turn - 1) % len(orders)]:
                    work, binary, source, row = programs[name]
                    result, elapsed = bench.observe([binary], work, 10)
                    require(
                        result.status == 0
                        and not result.stderr
                        and result.stdout == f"{checksum}\n".encode()
                        and elapsed > 0,
                        "timed result mismatch",
                    )
                    require(
                        (work / "program.spx").read_bytes() == source
                        and file_sha(binary) == row["binary_sha256"],
                        "artifact drift",
                    )
                    if turn:
                        row["samples_ns"].append(elapsed)
                    events.append(
                        dict(
                            name=name,
                            iterations=count,
                            round=turn,
                            elapsed_ns=elapsed,
                            stdout_sha256=sha(result.stdout),
                            exit=result.status,
                        )
                    )
    for row in rows:
        require(len(row["samples_ns"]) == 30, "sample count")
        row["median_ns"] = statistics.median(row["samples_ns"])
    require(
        identities == {k: file_sha(v) for k, v in paths.items()}
        and sources == {k: v.read_bytes() for k, v in files.items()},
        "input drift",
    )
    return dict(
        schema="semaprax.carried-quotient.v1",
        tools=identities,
        tokenizers=pins,
        sources=costs,
        boundaries=cases,
        rows=rows,
        events=events,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "node", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    print(json.dumps(measure(**vars(parser.parse_args())), sort_keys=True, indent=2))
