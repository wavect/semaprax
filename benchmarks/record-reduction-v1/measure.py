#!/usr/bin/env python3
"""Compare three programs that price and sum Copy records (#3868).

`staged` maps into an intermediate vector, `fused` makes one pass through a
callback and `loop` is that pass by hand. Every run must give the answer of the
Python oracle below, or the whole measurement is refused.
"""
import argparse
import importlib.util
import json
import math
import os
import platform
import re
import shutil
import statistics
import subprocess
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
SIBLING = HERE.parent / "matrix-multiply-v1/measure.py"
_spec = importlib.util.spec_from_file_location("matrix_measure", SIBLING)
matrix = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(matrix)
ADD, MUL, checked, digest = matrix.ADD, matrix.MUL, matrix.checked, matrix.digest

VARIANTS = ("staged", "fused", "loop")
SOURCES = {name: HERE / f"{name}.spx" for name in VARIANTS}
RUNNER = [Path(__file__).resolve(), SIBLING, HERE / "wasm.mjs", HERE / "allocations.c"]
GENERATED, ZERO, SUM_FAILS, BOTH_FAIL = range(4)
HUGE = 5 * 10**18
CONTROLS = {
    "empty": (GENERATED, 0),
    "single": (GENERATED, 1),
    "generated": (GENERATED, 257),
    "short-circuit": (ZERO, 9),
    "sum-overflow": (SUM_FAILS, 6),
    "late-transform-overflow": (BOTH_FAIL, 6),
}
QUICK_ROWS, FULL_ROWS = 1_000, 200_000
INTERPRETER_ROUNDS = 11
COUNTED_ROUNDS = 5
# The record-typed callbacks that a direct port would use.
UNSUPPORTED = {
    "record-parameter": "fn(Row) -> i64",
    "record-result": "fn(i64) -> Row",
}


def orders(scenario, count):
    rows, seed = [], 7
    for i in range(count):
        seed = (seed * 1103 + 12345) % 1000003
        if scenario == GENERATED:
            rows.append((seed % 3, seed // 3 % 8, seed // 24 % 1000))
        elif scenario == ZERO:
            rows.append((1, 0, 5))
        elif scenario == BOTH_FAIL and i + 1 == count:
            rows.append((0, 4, HUGE))
        elif i < 2:
            rows.append((0, 1, HUGE))
        else:
            rows.append((0, 1, -HUGE if scenario == SUM_FAILS and i == 2 else 5))
    return rows


def charge(kind, quantity, price):
    if kind == 2:
        return 0
    amount = checked(quantity * price, MUL)
    if kind == 1 and quantity > 0 and 1000 // quantity < 400:
        # SEMAPRAX division truncates toward zero, including negative amounts.
        part = abs(amount) // 10
        return amount - (-part if amount < 0 else part)
    return amount


def expected(scenario, count):
    """(amount, billed rows), or the first failure of map-then-sum."""
    rows = orders(scenario, count)
    try:
        amounts = [charge(*row) for row in rows]
        total = 0
        for amount in amounts:
            total = checked(total + amount, ADD)
    except matrix.Overflow as failure:
        return str(failure)
    return total, sum(row[1] > 0 and amount > 0 for row, amount in zip(rows, amounts))


def verify(target, label, answer, row):
    """Refuse a run that differs from the oracle, including its selected failure."""
    if isinstance(answer, str):
        good = row["exit"] == 1 and row["stdout_empty"]
        if target == "wasm":
            good = good and row["stderr"] == matrix.WASM_REASONS[answer]
        elif target == "native":
            good = good and row["stderr"] == f"SEMAPRAX checked arithmetic failure: {answer}"
        else:
            good = good and matrix.interpreter_failure(row["stderr"], answer)
    else:
        good = row["exit"] == 0 and not row["stderr"] and row["stdout"] == f"{answer[0]} {answer[1]}"
    if not good:
        raise SystemExit(f"{target}/{label}: expected {answer}; got {row}")


def text_bytes(artifact):
    """Machine code in a native executable, or None if `size` cannot tell."""
    darwin = platform.system() == "Darwin"
    if not shutil.which("size"):
        return None
    shown = subprocess.run(["size", "-m" if darwin else "-A", str(artifact)],
                           capture_output=True, text=True)
    found = re.search(r"Section __text: (\d+)" if darwin else r"^\.text\s+(\d+)", shown.stdout, re.M)
    return int(found[1]) if shown.returncode == 0 and found else None


def build_counter(directory, options):
    """The preloaded allocation counter, as `env` assignments."""
    darwin = platform.system() == "Darwin"
    library = Path(directory) / ("allocations.dylib" if darwin else "allocations.so")
    shape = ["-dynamiclib"] if darwin else ["-shared", "-fPIC"]
    result = matrix.run(["clang", "-std=c11", "-O1", *shape, str(HERE / "allocations.c"), "-o", str(library)],
                        options.seconds, options.mib, directory)
    if result["exit"] or result["stderr"]:
        raise SystemExit(f"allocation counter build failed: {result['stderr']}")
    return [f"{'DYLD_INSERT_LIBRARIES' if darwin else 'LD_PRELOAD'}={library}"]


def unsupported(options, directory):
    """Each refused callback type must still be refused for the stated reason."""
    found = {}
    for name, signature in UNSUPPORTED.items():
        source = Path(directory) / f"{name}.spx"
        source.write_text(
            'module bench.unsupported;\n\n@id("row")\nrecord Row {\n    @id("row.value")\n    value: i64,\n}\n\n'
            f'@id("hold")\nfn hold(callback: {signature}) -> i64\n{{\n    0\n}}\n\n'
            '@id("app.main")\nfn main() -> i64\n{\n    0\n}\n')
        row = matrix.run([options.semaprax.resolve(), "check", source],
                         options.seconds, options.mib, directory)
        if row["exit"] == 0 or "SPX-T287" not in row["stdout"] + row["stderr"]:
            raise SystemExit(f"{name}: expected SPX-T287; got {row}")
        found[name] = {"type": signature, "diagnostic": "SPX-T287"}
    return found


def count_allocations(launch, target, variant, rows, directory):
    """Heap requests of one more round; startup and input cancel out."""
    if target == "interpreter":
        return {"available": False, "reason": "the interpreter's own heap use is not the program's"}
    answer, seen = expected(GENERATED, rows), []
    for rounds in (1, COUNTED_ROUNDS):
        counts = Path(directory) / f"{target}-{variant}-{rounds}.count"
        verify(target, f"{variant} counted", answer, launch(variant, GENERATED, rows, rounds, counts))
        if not counts.is_file():
            raise SystemExit(f"{target}/{variant}: the allocation counter wrote nothing")
        raw = counts.read_bytes()
        if len(raw) > 128 or not re.fullmatch(rb"[0-9]+ (?:[0-9]+|-1)\n", raw):
            raise SystemExit(f"{target}/{variant}: malformed allocation counter")
        value = [int(part) for part in raw.split()]
        if target == "native" and value[1] < 0:
            raise SystemExit(f"{target}/{variant}: malformed allocation counter")
        seen.append(value)
    steps = COUNTED_ROUNDS - 1
    if target == "wasm":
        return {"available": False,
                "reason": "the module allocates vectors in its own memory without a host call",
                "host_vector_requests_per_round": (seen[1][0] - seen[0][0]) / steps,
                "linear_memory_bytes": seen[1][1] if seen[1][1] >= 0 else None}
    return {"available": True, "requests_per_round": (seen[1][0] - seen[0][0]) / steps,
            "bytes_per_round": (seen[1][1] - seen[0][1]) / steps}


def measure(launch, target, rows, rounds, repetitions):
    answer = expected(GENERATED, rows)
    cases = [(variant, count) for count in (1, rounds) for variant in VARIANTS]
    samples = {case: [] for case in cases}
    for variant in VARIANTS:  # Untimed: warms the file cache.
        verify(target, variant, answer, launch(variant, GENERATED, rows, 1))
    for turn in range(repetitions):
        shift = turn % len(cases)
        for variant, count in cases[shift:] + cases[:shift]:
            row = launch(variant, GENERATED, rows, count)
            verify(target, variant, answer, row)
            samples[variant, count].append(row)
    record = {"rows": rows, "rounds": rounds, "answer": answer, "variants": {}}
    warm = {}
    for variant in VARIANTS:
        middle = {count: {key: statistics.median(row[key] for row in samples[variant, count])
                          for key in ("wall_ms", "cpu_ms", "peak_bytes")} for count in (1, rounds)}
        warm[variant] = (middle[rounds]["wall_ms"] - middle[1]["wall_ms"]) / (rounds - 1)
        record["variants"][variant] = {
            "one_round": middle[1], "all_rounds": middle[rounds],
            "warm_wall_ms_per_round": warm[variant],
            "warm_cpu_ms_per_round": (middle[rounds]["cpu_ms"] - middle[1]["cpu_ms"]) / (rounds - 1),
            "wall_samples_ms": {str(count): [row["wall_ms"] for row in samples[variant, count]]
                                for count in (1, rounds)},
        }
    for name, over, under in (("staged_over_fused", "staged", "fused"), ("fused_over_loop", "fused", "loop")):
        # Noise can exceed a small difference; then there is no ratio to report.
        record[name] = warm[over] / warm[under] if min(warm[over], warm[under]) > 0 else None
    return record


def benchmark(options):
    compiler = options.semaprax.resolve()
    inputs = [compiler, *SOURCES.values(), *RUNNER]
    before = {path: digest(path) for path in inputs}
    document = {
        "schema": "semaprax.record-reduction.v1", "profile": "quick" if options.quick else "full",
        "provenance_claims": {"compiler_commit": options.commit, "compiler_profile": options.profile,
                              "verified": False},
        "compiler_sha256": before[compiler],
        "source_sha256": {name: before[path] for name, path in SOURCES.items()},
        "runner_sha256": {path.name if path != SIBLING else "matrix-multiply-v1/measure.py": before[path]
                          for path in RUNNER},
        "host": {"platform": platform.platform(), "machine": platform.machine(), "cpu_count": os.cpu_count()},
        "limits": {"seconds": options.seconds, "mib": options.mib},
        "repetitions": options.repetitions, "load_before": os.getloadavg(), "targets": {},
    }
    with tempfile.TemporaryDirectory(prefix="spx-records-", dir=options.scratch) as directory:
        document["unsupported"] = unsupported(options, directory)
        for target in options.target:
            record = {"artifacts": {}}
            prefixes, identities, preload = {}, [], []
            if target == "native":
                preload = build_counter(directory, options)
                counter = Path(preload[0].split("=", 1)[1])
                identities.append(counter)
                record.update(reported_clang_version=matrix.first_line(["clang", "--version"]),
                              checkout_native_flags=matrix.native_flags(),
                              allocation_counter_sha256=digest(counter))
            elif target == "wasm":
                node = shutil.which("node")
                if not node:
                    raise SystemExit("the wasm target needs node")
                record["node"] = matrix.first_line([node, "--version"])
                record["node_sha256"] = digest(node)
                identities.extend((Path(node), HERE / "wasm.mjs"))
            for variant, source in SOURCES.items():
                if target == "interpreter":
                    prefixes[variant] = [compiler, "run", source, "--max-steps", matrix.MAX_STEPS, "--"]
                    identities.append(compiler)
                    continue
                artifact = Path(directory) / f"{target}-{variant}"
                built = matrix.run([compiler, "build", source, "--target",
                                    "native" if target == "native" else "web", "-o", artifact],
                                   options.seconds, options.mib, directory)
                if built["exit"] or built["stderr"]:
                    raise SystemExit(f"{target}/{variant} build failed: {built['stderr']}")
                code = artifact if target == "native" else artifact / "app.wasm"
                size = {"build_ms": built["wall_ms"], "sha256": digest(code), "file_bytes": code.stat().st_size}
                identities.append(code)
                if target == "native":
                    prefixes[variant] = [artifact]
                    size["text_bytes"] = text_bytes(artifact)
                else:
                    prefixes[variant] = [node, HERE / "wasm.mjs", artifact]
                    identities.append(artifact / "semaprax.js")
                    size["loader_bytes"] = (artifact / "semaprax.js").stat().st_size
                    size["loader_sha256"] = digest(artifact / "semaprax.js")
                record["artifacts"][variant] = size
            pinned = {path: digest(path) for path in identities}

            def launch(variant, scenario, rows, rounds, counts=None):
                # `env` keeps the preload away from the runner's own children.
                prefix = ["/usr/bin/env", f"SPX_COUNT_FILE={counts}", *preload] if counts else []
                if any(digest(path) != value for path, value in pinned.items()):
                    raise SystemExit("an executable or generated file changed before a sample")
                row = matrix.run([*prefix, *prefixes[variant], scenario, rows, rounds],
                                 options.seconds, options.mib, directory)
                if any(digest(path) != value for path, value in pinned.items()):
                    raise SystemExit("an executable or generated file changed during a sample")
                return row

            record["controls"] = {}
            for name, (scenario, rows) in CONTROLS.items():
                answer = expected(scenario, rows)
                for variant in VARIANTS:
                    verify(target, f"{variant}/{name}", answer, launch(variant, scenario, rows, 2))
                record["controls"][name] = answer
            small = options.quick or target == "interpreter"
            rows = QUICK_ROWS if small else FULL_ROWS
            rounds = min(options.rounds, INTERPRETER_ROUNDS) if target == "interpreter" else options.rounds
            record["allocations"] = {variant: count_allocations(launch, target, variant, rows, directory)
                                     for variant in VARIANTS}
            record["workload"] = measure(launch, target, rows, rounds, options.repetitions)
            document["targets"][target] = record
            print(target, {key: record["workload"][key] for key in ("staged_over_fused", "fused_over_loop")},
                  flush=True)
    if any(digest(path) != value for path, value in before.items()):
        raise SystemExit("compiler, source or runner changed during measurement")
    document["load_after"] = os.getloadavg()
    return document


def arguments(values=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--semaprax", type=Path, required=True)
    parser.add_argument("--commit", required=True, help="claimed compiler revision (not verified)")
    parser.add_argument("--profile", required=True, help="claimed compiler build profile (not verified)")
    parser.add_argument("--target", action="append", choices=("native", "wasm", "interpreter"),
                        help="repeatable; native alone by default")
    parser.add_argument("--quick", action="store_true", help=f"{QUICK_ROWS} rows on every target")
    parser.add_argument("--rounds", type=int, default=201,
                        help=f"at most {INTERPRETER_ROUNDS} are used for the interpreter")
    parser.add_argument("--repetitions", type=int, default=5)
    parser.add_argument("--seconds", type=float, default=60, help="limit of each process")
    parser.add_argument("--mib", type=int, default=1024, help="resident limit of each process")
    parser.add_argument("--scratch", type=Path, help="existing scratch parent (default: output directory)")
    parser.add_argument("--output", type=Path, required=True, help="a file that does not exist")
    options = parser.parse_args(values)
    options.target = list(dict.fromkeys(options.target or ["native"]))
    if not 2 <= options.rounds <= 5000 or not 1 <= options.repetitions <= 20:
        parser.error("rounds must be 2..5000 and repetitions 1..20")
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
