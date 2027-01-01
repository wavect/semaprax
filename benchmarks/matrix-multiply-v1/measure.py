#!/usr/bin/env python3
"""Compare a scalar and a blocked checked matrix multiply in SEMAPRAX (#3866).

One source holds both kernels and is built once per target. Every run must give
the answer of the Python oracle below, or the whole measurement is refused.
"""
import argparse
import hashlib
import json
import math
import operator
import os
import platform
import re
import shutil
import signal
import statistics
import subprocess
import tempfile
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
SOURCE = HERE / "matrix.spx"
FLAGS_SOURCE = HERE.parents[1] / "src/codegen/native_emit/compiler.rs"
MODULUS = 1000003
I64_MAX = 2**63 - 1
MAX_STEPS = 160_000_000
SCALAR, BLOCKED, COMPARED = 0, 1, 2
SMALL, WIDE, FAILING = 0, 1, 2
ADD, MUL = "addition overflow", "multiplication overflow"
WASM_REASONS = {ADD: "semaprax.arithmetic.v1/1", MUL: "semaprax.arithmetic.v1/3"}
# name: (kind, (rows, inner, cols), the path the blocked kernel must select)
CONTROLS = {
    "empty-rows": (SMALL, (0, 5, 4), 1),
    "empty-inner": (SMALL, (3, 0, 5), 1),
    "empty-cols": (SMALL, (4, 3, 0), 1),
    "non-tile": (SMALL, (3, 5, 7), 1),
    "wide-fallback": (WIDE, (5, 17, 6), 2),
    "first-failure": (FAILING, (2, 3, 5), 2),
}
QUICK = {"small": (17, 19, 13)}
FULL = {
    "square-320": (320, 320, 320),
    "rectangular": (200, 520, 64),
    "non-tile": (129, 131, 127),
}


class Overflow(Exception):
    pass


def checked(value, reason):
    if not -I64_MAX - 1 <= value <= I64_MAX:
        raise Overflow(reason)
    return value


def remainder(value):
    """`%` of SEMAPRAX: the sign of the dividend."""
    return value % MODULUS if value >= 0 else -(-value % MODULUS)


def filled(count, seed, scale, offset):
    cells = []
    for _ in range(count):
        seed = (seed * 1103 + 12345) % MODULUS
        cells.append((seed % 65536 - 32768) * scale + offset)
    return cells


def inputs(kind, shape):
    rows, inner, cols = shape
    if kind == FAILING:
        right = [0] * (inner * cols)
        right[0] = right[cols] = 2500000000000000000
        right[1] = 4000000000000000000
        return [3] * (rows * inner), right
    return (filled(rows * inner, 7, 1, 0),
            filled(inner * cols, 11, 2**30 if kind == WIDE else 1, 0))


def expected(kind, shape):
    """The checksum, or the first failure in row order."""
    rows, inner, cols = shape
    left, right = inputs(kind, shape)
    columns = [right[col::cols] for col in range(cols)]
    check = rows * cols
    try:
        for row in range(rows):
            line = left[row * inner:(row + 1) * inner]
            for column in columns:
                if kind == SMALL:  # At most 4096 products below 2**31.
                    total = sum(map(operator.mul, line, column))
                else:
                    total = 0
                    for a, b in zip(line, column):
                        total = checked(total + checked(a * b, MUL), ADD)
                check = remainder(check * 31 + remainder(total))
    except Overflow as failure:
        return str(failure)
    return check


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def run(command, seconds, mib, scratch=None):
    """One process group, killed at its deadline or memory limit."""
    stopped, reason = threading.Event(), []
    with tempfile.TemporaryFile(dir=scratch) as out, tempfile.TemporaryFile(dir=scratch) as err:
        start = time.perf_counter()
        env = os.environ.copy()
        if scratch is not None:
            env["TMPDIR"] = str(scratch)
        child = subprocess.Popen(list(map(str, command)), stdin=subprocess.DEVNULL,
                                 stdout=out, stderr=err, start_new_session=True, env=env)

        def watch():
            while not stopped.wait(0.25):
                found = subprocess.run(["ps", "-o", "rss=", "-p", str(child.pid)],
                                       capture_output=True, text=True).stdout.strip()
                late = time.perf_counter() - start > seconds
                large = found.isdigit() and int(found) > mib * 1024
                noisy = os.fstat(out.fileno()).st_size > 65536 or os.fstat(err.fileno()).st_size > 65536
                if (late or large or noisy) and not stopped.is_set():
                    reason.append("time limit" if late else "memory limit" if large else "output limit")
                    try:
                        os.killpg(child.pid, signal.SIGKILL)
                    except ProcessLookupError:
                        pass
                    return

        watcher = threading.Thread(target=watch, daemon=True)
        watcher.start()
        _, status, usage = os.wait4(child.pid, 0)
        wall = time.perf_counter() - start
        stopped.set()
        watcher.join()
        child.returncode = os.waitstatus_to_exitcode(status)
        out.seek(0)
        err.seek(0)
        stdout_bytes = out.read(65537)
        stderr_bytes = err.read(65537)
        if len(stdout_bytes) > 65536 or len(stderr_bytes) > 65536:
            raise SystemExit("process output exceeds 65536 bytes")
        stdout = stdout_bytes.decode(errors="replace").removesuffix("\n")
        stderr = stderr_bytes.decode(errors="replace").removesuffix("\n")
    peak = usage.ru_maxrss * (1 if platform.system() == "Darwin" else 1024)
    if peak > mib * 1024 * 1024:
        reason.append("memory limit")
    if reason:
        raise SystemExit(f"{reason[0]}: {' '.join(map(str, command))}")
    return {"exit": child.returncode, "stdout": stdout, "stdout_empty": not stdout_bytes, "stderr": stderr,
            "wall_ms": 1000 * wall, "cpu_ms": 1000 * (usage.ru_utime + usage.ru_stime),
            "peak_bytes": peak}


def verify(target, name, mode, path, answer, row):
    """Refuse a run that differs from the oracle, including its selected failure."""
    if isinstance(answer, str):
        good = row["exit"] == 1 and row.get("stdout_empty", not row["stdout"])
        if target == "wasm":
            good = good and row["stderr"] == WASM_REASONS[answer]
        elif target == "native":
            good = good and row["stderr"] == f"SEMAPRAX checked arithmetic failure: {answer}"
        else:
            good = good and interpreter_failure(row["stderr"], answer)
    else:
        selected = 0 if mode == SCALAR else path
        good = (row["exit"] == 0 and not row["stderr"]
                and row["stdout"] == f"{selected} {answer} 0")
    if not good:
        raise SystemExit(f"{target}/{name} mode {mode}: expected {answer}, path {path}; got {row}")


def interpreter_failure(stderr, answer):
    """Check the single selected status and its bounded diagnostic lines."""
    lines = stderr.splitlines()
    prefix = "single-file execution failed with language status "
    if lines and lines[0].startswith("error: "):
        if not lines[0].startswith(f"error: {answer} at "):
            return False
        lines = lines[1:]
    if not lines or not lines[0].startswith(prefix):
        return False
    try:
        status, end = json.JSONDecoder().raw_decode(lines[0][len(prefix):])
    except ValueError:
        return False
    code = {ADD: 1, MUL: 3}[answer]
    return (isinstance(status, dict) and type(status.get("code")) is int
            and status.get("retryable") is False
            and status == {"schema": "semaprax.status.v1", "domain_id": "semaprax.arithmetic.v1",
                       "code": code, "class": "arithmetic", "retryable": False}
            and lines[0][len(prefix) + end:] == f" ({answer})"
            and len(lines) == 4
            and all(line.startswith(head) for line, head in zip(
                lines[1:], ("  fault: ", "  operands: ", "  source: "))))


def measure(launch, target, name, shape, rounds, repetitions):
    answer = expected(SMALL, shape)

    def once(mode, count):
        row = launch(mode, SMALL, shape, count)
        verify(target, name, mode, 1, answer, row)
        return row

    once(COMPARED, 1)  # Untimed: compares every cell and warms the file cache.
    cases = [(mode, count) for mode in (SCALAR, BLOCKED) for count in (1, rounds)]
    samples = {case: [] for case in cases}
    for turn in range(repetitions):
        shift = turn % len(cases)
        for case in cases[shift:] + cases[:shift]:
            samples[case].append(once(*case))
    record = {"shape": shape, "elements": [shape[0] * shape[1], shape[1] * shape[2]],
              "multiplications": shape[0] * shape[1] * shape[2], "checksum": answer}
    for label, mode in (("scalar", SCALAR), ("blocked", BLOCKED)):
        middle = {count: {key: statistics.median(row[key] for row in samples[mode, count])
                          for key in ("wall_ms", "cpu_ms", "peak_bytes")} for count in (1, rounds)}
        record[label] = {
            "path": "scalar" if mode == SCALAR else "tiled",
            "one_round": middle[1], "all_rounds": middle[rounds],
            "warm_cpu_ms_per_round": (middle[rounds]["cpu_ms"] - middle[1]["cpu_ms"]) / (rounds - 1),
            "warm_wall_ms_per_round": (middle[rounds]["wall_ms"] - middle[1]["wall_ms"]) / (rounds - 1),
            "wall_samples_ms": {str(count): [row["wall_ms"] for row in samples[mode, count]]
                                for count in (1, rounds)},
        }
    warm = [record[label]["warm_wall_ms_per_round"] for label in ("scalar", "blocked")]
    # Noise can exceed a small difference; then there is no ratio to report.
    record["scalar_over_blocked"] = warm[0] / warm[1] if min(warm) > 0 else None
    return record


def first_line(command):
    return subprocess.run(command, capture_output=True, text=True, check=True).stdout.splitlines()[0]


def native_flags():
    """The flags in this checkout; the binary must be built from it."""
    block = re.search(r"compiler\.args\(\[(.*?)\]\);", FLAGS_SOURCE.read_text(), re.S)
    return re.findall(r'^\s*"(-[^"]+)",', block[1], re.M) if block else None


def benchmark(options):
    compiler = options.semaprax.resolve()
    document = {
        "schema": "semaprax.matrix-multiply.v1", "profile": "quick" if options.quick else "full",
        "provenance_claims": {"compiler_commit": options.commit,
                              "compiler_profile": options.profile,
                              "verified": False},
        "compiler_sha256": digest(compiler), "source_sha256": digest(SOURCE),
        "runner_sha256": [digest(__file__), digest(HERE / "wasm.mjs")],
        "host": {"platform": platform.platform(), "machine": platform.machine(),
                 "cpu_count": os.cpu_count()},
        "limits": {"seconds": options.seconds, "mib": options.mib},
        "rounds": options.rounds, "repetitions": options.repetitions,
        "load_before": os.getloadavg(), "targets": {},
    }
    with tempfile.TemporaryDirectory(prefix="spx-matrix-", dir=options.scratch) as directory:
        for target in options.target:
            artifact = Path(directory) / target
            record = {"builds": 0}
            if target != "interpreter":
                kind = "native" if target == "native" else "web"
                built = run([compiler, "build", SOURCE, "--target", kind, "-o", artifact],
                            options.seconds, options.mib, directory)
                if built["exit"] or built["stderr"]:
                    raise SystemExit(f"{target} build failed: {built['stderr']}")
                record.update(builds=1, build_ms=built["wall_ms"])
            if target == "native":
                prefix, separator = [artifact], []
                record.update(reported_clang_version=first_line(["clang", "--version"]),
                              checkout_native_flags=native_flags(),
                              executable_sha256=digest(artifact), artifact_sha256=digest(artifact))
                identities = [(artifact, record["executable_sha256"])]
            elif target == "wasm":
                node = shutil.which("node")
                if not node:
                    raise SystemExit("the wasm target needs node")
                prefix, separator = [node, HERE / "wasm.mjs", artifact], []
                record.update(node=first_line([node, "--version"]), flags=[],
                              executable_sha256=digest(node),
                              artifact_sha256=digest(artifact / "app.wasm"),
                              loader_sha256=digest(artifact / "semaprax.js"))
                identities = [(Path(node), record["executable_sha256"]),
                              (artifact / "app.wasm", record["artifact_sha256"]),
                              (artifact / "semaprax.js", record["loader_sha256"]),
                              (HERE / "wasm.mjs", document["runner_sha256"][1])]
            else:
                prefix = [compiler, "run", SOURCE, "--max-steps", MAX_STEPS]
                separator = ["--"]
                record.update(flags=["--max-steps", str(MAX_STEPS)],
                              executable_sha256=document["compiler_sha256"])
                identities = [(compiler, record["executable_sha256"])]

            def launch(mode, kind, shape, rounds):
                if any(digest(path) != expected_hash for path, expected_hash in identities):
                    raise SystemExit("executable or generated runtime changed before a sample")
                result = run([*prefix, *separator, mode, kind, *shape, rounds],
                             options.seconds, options.mib, directory)
                if any(digest(path) != expected_hash for path, expected_hash in identities):
                    raise SystemExit("executable or generated runtime changed during a sample")
                return result

            record["controls"] = {}
            for name, (kind, shape, path) in CONTROLS.items():
                answer = expected(kind, shape)
                for mode in (SCALAR, BLOCKED, COMPARED):
                    verify(target, name, mode, path, answer, launch(mode, kind, shape, 1))
                record["controls"][name] = {
                    "shape": shape, "answer": answer,
                    "blocked_path": "tiled" if path == 1 else "fallback"}
            # The interpreter's step limit admits only the small workload.
            workloads = QUICK if options.quick or target == "interpreter" else FULL
            record["workloads"] = {
                name: measure(launch, target, name, shape, options.rounds, options.repetitions)
                for name, shape in workloads.items()}
            document["targets"][target] = record
            print(target, {name: row["scalar_over_blocked"]
                           for name, row in record["workloads"].items()}, flush=True)
    if digest(compiler) != document["compiler_sha256"] or digest(SOURCE) != document["source_sha256"]:
        raise SystemExit("compiler or source changed during measurement")
    document["load_after"] = os.getloadavg()
    return document


def arguments(values=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--semaprax", type=Path, required=True)
    parser.add_argument("--commit", required=True, help="claimed compiler revision (not verified)")
    parser.add_argument("--profile", required=True, help="claimed compiler build profile (not verified)")
    parser.add_argument("--target", action="append", choices=("native", "wasm", "interpreter"),
                        help="repeatable; native alone by default")
    parser.add_argument("--quick", action="store_true", help="controls and one small workload")
    parser.add_argument("--rounds", type=int, default=5)
    parser.add_argument("--repetitions", type=int, default=3)
    parser.add_argument("--seconds", type=float, default=60, help="limit of each process")
    parser.add_argument("--mib", type=int, default=1024, help="resident limit of each process")
    parser.add_argument("--scratch", type=Path, help="existing scratch parent (default: output directory)")
    parser.add_argument("--output", type=Path, required=True, help="a file that does not exist")
    options = parser.parse_args(values)
    options.target = list(dict.fromkeys(options.target or ["native"]))
    if not 2 <= options.rounds <= 16 or not 1 <= options.repetitions <= 20:
        parser.error("rounds must be 2..16 and repetitions 1..20")
    if not math.isfinite(options.seconds) or options.seconds <= 0 or options.mib <= 0:
        parser.error("limits must be positive")
    if options.output.exists():
        parser.error("the output exists")
    options.scratch = (options.scratch or options.output.parent).resolve()
    if not options.scratch.is_dir():
        parser.error("scratch parent must be an existing directory")
    return options


def main(values=None):
    options = arguments(values)
    document = benchmark(options)
    with options.output.open("x", encoding="utf-8") as output:
        json.dump(document, output, indent=1, sort_keys=True)
        output.write("\n")


if __name__ == "__main__":
    main()
