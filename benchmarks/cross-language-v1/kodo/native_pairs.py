"""Opt-in local native runs of pinned Kōdo fixtures and matching SEMAPRAX tasks."""

import argparse
import json
import math
import os
from pathlib import Path
import platform
import re
import statistics
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
from verify import (  # noqa: E402
    PIN,
    HERE,
    TASKS,
    FUNCTIONS,
    file_sha,
    prompt_cases,
    require,
    sha,
    source_for,
    upstream,
)

ALL_TASKS = TASKS + (
    "v011-sum-list",
    "v012-min-list",
    "v013-max-list",
    "v014-linear-search",
    "v015-count-positive",
    "v016-running-max",
    "v017-safe-get",
    "v018-binary-search",
    "v019-bubble-sort",
    "v020-merge-sorted",
)
ROOTS = (0, 1, 2, 9, 15, 24, 25, 26, 144, 999999, 1000000, 1000001, 9223372036854775807)
REPETITIONS = 7


def inputs(repo, task):
    key = task[:4]
    raw = upstream(repo, f"tasks/{task}.json")
    spec = json.loads(raw)
    require(
        spec["id"] == task and spec["solution"] == f"solutions/{key}.ko",
        "task identity",
    )
    source = upstream(repo, spec["solution"])
    expected = spec["checks"]["output_matches"].encode("ascii")
    require(
        re.fullmatch(rb"(-?(0|[1-9][0-9]*)\n)+", expected), "non-integer expectation"
    )
    return (
        spec,
        source,
        expected,
        dict(case=key, task_sha256=sha(raw), solution_sha256=sha(source)),
    )


def entry(source, expression):
    """Only these ten reviewed upstream solutions have this exact entrypoint."""
    marker = b"    fn main() -> Int {\n"
    require(source.count(marker) == 1, "entrypoint missing or ambiguous")
    prefix, old = source.split(marker)
    require(
        re.fullmatch(
            rb"(        print_int\([^\n]+\)\n)+        return 0\n    }\n}\n", old
        ),
        "unrecognized main",
    )
    require(
        re.fullmatch(r"[a-z_]+\(-?\d+(?:, -?\d+)*\)", expression),
        "invalid scalar input",
    )
    # Kōdo's own solutions spell negative constants as subtraction.
    call = expression.replace("-", "0 - ").encode("ascii")
    return (
        prefix
        + marker
        + b"        print_int("
        + call
        + b")\n        return 0\n    }\n}\n"
    )


def invoke(cmd, work, env, limit):
    start = time.monotonic_ns()
    run = subprocess.run(
        cmd,
        cwd=work,
        env=env,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        timeout=limit,
    )
    elapsed = time.monotonic_ns() - start
    require(len(run.stdout) <= 1048576 and len(run.stderr) <= 1048576, "output limit")
    return run, elapsed


def native(args, lang, source, expected, repetitions=0):
    """All programs are known local fixtures. Never execute receipt-supplied code."""
    with tempfile.TemporaryDirectory(prefix="native-pair-") as tmp:
        work = Path(tmp).resolve()
        target = work / "result"
        name = "case.ko" if lang == "kodo" else "case.spx"
        (work / name).write_bytes(source)
        env = {
            "PATH": os.defpath,
            "LC_ALL": "C",
            "HOME": str(work),
            "TMPDIR": str(work),
            "CLANG_MODULE_CACHE_PATH": str(work / "clang-cache"),
        }
        if lang == "kodo":
            env["KODO_RUNTIME_LIB"] = str(args.runtime)
            if args.z3_library:
                env["DYLD_LIBRARY_PATH"] = str(args.z3_library.parent)
            cmd = [args.kodoc, "build", name, "-o", target]
        else:
            require(lang == "semaprax", "unsupported language")
            cmd = [args.compiler, "build", name, "--target", "native", "-o", target]
        result = dict(source_sha256=sha(source), expected=expected.decode("ascii"))
        phase = "build"
        try:
            build, build_ns = invoke(cmd, work, env, 90)
            result.update(build_status=build.returncode, build_ns=build_ns)
            if build.returncode or not target.is_file() or target.is_symlink():
                return dict(
                    result,
                    outcome="build_failed",
                    diagnostic=build.stderr[:512]
                    .decode(errors="replace")
                    .replace(str(work), "<work>"),
                )
            result.update(
                binary_bytes=target.stat().st_size, binary_sha256=file_sha(target)
            )
            phase = "run"
            samples = []
            for index in range(repetitions + 1):
                proc, elapsed = invoke([target], work, env, 10)
                result.update(
                    run_status=proc.returncode,
                    stdout=proc.stdout.decode("utf-8", "replace"),
                    stderr=proc.stderr[:512].decode("utf-8", "replace"),
                )
                if proc.returncode or proc.stderr:
                    return dict(result, outcome="run_failed")
                if proc.stdout != expected:
                    return dict(result, outcome="mismatch")
                if index:
                    samples.append(elapsed)
            if samples:
                result.update(
                    warm_invocations_ns=samples, median_ns=statistics.median(samples)
                )
            return dict(result, outcome="matched")
        except subprocess.TimeoutExpired:
            return dict(result, outcome=phase + "_timeout")
        except OSError as error:
            return dict(result, outcome=phase + "_failed", errno=error.errno)


def baseline(args):
    rows = []
    for task in ALL_TASKS:
        _, source, expected, row = inputs(args.kodo, task)
        rows.append(dict(row, kodo=native(args, "kodo", source, expected)))
    return rows, all(row["kodo"]["outcome"] == "matched" for row in rows)


def paired(args):
    rows = []
    good = True
    for i, task in enumerate(TASKS):
        if args.mode == "floor" and task != "v010-int-sqrt":
            continue
        spec, ko, _, identity = inputs(args.kodo, task)
        spx = (HERE / (task[:4] + ".spx")).read_bytes()
        examples = prompt_cases(spec, FUNCTIONS[i])
        probes = (
            [(f"isqrt({n})", math.isqrt(n)) for n in ROOTS]
            if args.mode == "floor"
            else examples[:1]
        )
        for expr, oracle in probes:
            expected = f"{oracle}\n".encode()
            sources = {"kodo": entry(ko, expr), "semaprax": source_for(spx, expr)}
            order = list(sources) if len(rows) % 2 == 0 else list(reversed(sources))
            row = dict(
                identity, call=expr, oracle=oracle, order=order, fixture_sha256=sha(spx)
            )
            for lang in order:
                obs = native(
                    args,
                    lang,
                    sources[lang],
                    expected,
                    REPETITIONS if args.mode == "latency" else 0,
                )
                row[lang] = obs
                # A well-formed upstream counterexample is an observation.
                mismatch = (
                    args.mode == "floor"
                    and lang == "kodo"
                    and obs["outcome"] == "mismatch"
                    and re.fullmatch(r"-?(0|[1-9][0-9]*)\n", obs["stdout"])
                )
                if obs["outcome"] != "matched" and not mismatch:
                    good = False
            rows.append(row)
    return rows, good


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("mode", choices=("baseline", "floor", "latency"))
    parser.add_argument("--kodo", required=True, type=Path)
    parser.add_argument("--kodoc", required=True, type=Path)
    parser.add_argument("--runtime", required=True, type=Path)
    parser.add_argument("--compiler", type=Path)
    parser.add_argument(
        "--z3-library", type=Path, help="local macOS libz3.dylib for kodoc"
    )
    args = parser.parse_args()
    binaries = {"kodoc": args.kodoc, "kodo_runtime": args.runtime}
    if args.z3_library:
        require(
            args.z3_library.name == "libz3.dylib" and platform.system() == "Darwin",
            "macOS Z3 path",
        )
        binaries["z3"] = args.z3_library
    if args.mode != "baseline":
        binaries["semaprax"] = args.compiler
    require(
        all(p and p.is_absolute() and p.is_file() for p in binaries.values()),
        "absolute artifact paths required",
    )
    require(
        all(
            os.access(p, os.X_OK)
            for k, p in binaries.items()
            if k in ("kodoc", "semaprax")
        ),
        "compiler not executable",
    )
    hashes = {k: file_sha(p) for k, p in binaries.items()}
    rows, good = baseline(args) if args.mode == "baseline" else paired(args)
    require(
        hashes == {k: file_sha(p) for k, p in binaries.items()},
        "binary changed during execution",
    )
    print(
        json.dumps(
            dict(
                schema=f"semaprax.kodo-native-{args.mode}.v1",
                kodo_commit=PIN,
                host=dict(
                    system=platform.system(),
                    machine=platform.machine(),
                    release=platform.release(),
                ),
                tools=hashes,
                cases=rows,
            ),
            indent=2,
            sort_keys=True,
        )
    )
    return 0 if good else 1


if __name__ == "__main__":
    sys.exit(main())
