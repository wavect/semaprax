#!/usr/bin/env python3
"""Measure what an agent waits for: check, build and run of small programs.

Every number is one whole process, started fresh, as in the recorded
comparisons. Nothing is built or fetched here except the programs themselves.
Runs of one program are interleaved, and the load average is stored with it.
"""

import argparse
import hashlib
import json
import os
import platform
import re
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
BENCH = HERE.parent
KODO = BENCH / "cross-language-v1" / "kodo"
# The first prompt of each scalar task, as in kodo/local-latency.json.
KODO_CALLS = {
    "v001": 5, "v002": 3, "v003": 7, "v004": 7, "v005": 5,
    "v006": 1, "v007": 0, "v008": 4, "v009": 1024, "v010": 0,
}
MAX_STEPS = 160_000_000
LIMIT = 600


def programs():
    found = {}
    for suite in "native-loops-v1", HERE.name:
        for source in sorted((BENCH / suite / "programs").glob("*.spx")):
            found[f"{suite}/{source.stem}"] = (source, HERE / "js" / f"{source.stem}.mjs")
    found["recorded/sum64"] = (BENCH.parent / "proofs" / "darwin-sum" / "sum.spx", None)
    found["recorded/map100000"] = (BENCH / "cross-language-v1" / "ailangcore" / "scale.spx", None)
    return found


def run(command, instructions=False):
    """One fresh process: output, exit, milliseconds, peak bytes."""
    counted = instructions and platform.system() == "Darwin"
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        start = time.perf_counter()
        child = subprocess.Popen([*(["/usr/bin/time", "-l"] if counted else []), *map(str, command)],
                                 stdin=subprocess.DEVNULL, stdout=out, stderr=err)
        _, status, usage = os.wait4(child.pid, 0)
        wall = time.perf_counter() - start
        child.returncode = os.waitstatus_to_exitcode(status)
        out.seek(0)
        err.seek(0)
        stdout, stderr = out.read().decode(), err.read().decode()
    row = {
        "exit": child.returncode,
        "stdout": stdout.strip()[-200:],
        "stderr": stderr.strip()[:300],
        "wall_ms": round(1000 * wall, 3),
        "cpu_ms": round(1000 * (usage.ru_utime + usage.ru_stime), 3),
        "peak_bytes": usage.ru_maxrss * (1 if platform.system() == "Darwin" else 1024),
    }
    if counted:
        found = re.search(r"(\d+)\s+instructions retired", stderr)
        row["instructions"] = int(found[1]) if found else None
    return row


def summary(rows):
    """The median of every measure, and each wall time."""
    return {
        **{key: statistics.median(row[key] for row in rows)
           for key in ("wall_ms", "cpu_ms", "peak_bytes")},
        "wall_samples_ms": [row["wall_ms"] for row in rows],
    }


def measure(compiler, node, source, script, scratch, repetitions):
    binary, web = scratch / "native", scratch / "web"
    record = {"source_sha256": hashlib.sha256(source.read_bytes()).hexdigest(),
              "load_average": [round(value, 2) for value in os.getloadavg()]}
    samples, refused = {}, {}

    def attempt(stage, command, expected=None):
        if stage in refused:
            return None
        row = run(command)
        if row["exit"] or (expected is not None and row["stdout"] != expected):
            refused[stage] = {key: row[key] for key in ("exit", "stdout", "stderr", "wall_ms")}
            samples.pop(stage, None)
            return None
        samples.setdefault(stage, []).append(row)
        return row

    for turn in range(repetitions):
        attempt("check", [compiler, "check", source])
        for stage, target, output in (("native_build", "native", binary), ("web_build", "web", web)):
            fresh = output.with_name(f"{output.name}-{turn}")
            attempt(stage, [compiler, "build", source, "--target", target, "-o", fresh])
    binary, web = binary.with_name("native-0"), web.with_name("web-0")
    # The system inspects a new executable at its first start, so that is untimed.
    first = run([binary]) if binary.exists() else {"exit": None}
    answer = first["stdout"] if first["exit"] == 0 else None
    for _ in range(repetitions if answer is not None else 0):
        attempt("native_run", [binary], answer)
        if "web_build" not in refused:
            attempt("wasm_run", [node, HERE / "wasm.mjs", web], answer)
        attempt("interpreter_run", [compiler, "run", source, "--max-steps", MAX_STEPS], answer)
        if script is not None:
            attempt("node_run", [node, script], answer)
    record.update(answer=answer, stages={key: summary(rows) for key, rows in samples.items()})
    if answer is not None:
        record["native_instructions"] = run([binary], True).get("instructions")
    if refused:
        record["refused"] = refused
    record["load_average_after"] = [round(value, 2) for value in os.getloadavg()]
    return record


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--semaprax", required=True, type=Path)
    parser.add_argument("--profile", required=True, help="how that compiler was built")
    parser.add_argument("--commit", required=True)
    parser.add_argument("--node", default="node")
    parser.add_argument("--repetitions", type=int, default=3)
    parser.add_argument("--only", action="append", help="part of a program name; repeatable")
    parser.add_argument("--output", required=True, type=Path)
    options = parser.parse_args()
    compiler = options.semaprax.resolve()

    def version(command):
        return subprocess.run(command, capture_output=True, text=True).stdout.splitlines()[0]

    def wanted(name):
        return not options.only or any(part in name for part in options.only)

    document = {
        "schema": "semaprax.agent-programs.v1",
        "host": {"platform": platform.platform(), "machine": platform.machine(),
                 "cpu_count": os.cpu_count(), "clang": version(["clang", "--version"]),
                 "node": version([options.node, "--version"])},
        "compiler": {"sha256": hashlib.sha256(compiler.read_bytes()).hexdigest(),
                     "profile": options.profile, "commit": options.commit},
        "repetitions": options.repetitions,
        "programs": {},
    }
    cases = {name: (*case, None) for name, case in programs().items()}
    for key, answer in KODO_CALLS.items():
        cases[f"kodo/{key}"] = (KODO / f"{key}.spx", None, answer)
    for name, (source, script, expected) in cases.items():
        if not wanted(name):
            continue
        with tempfile.TemporaryDirectory(prefix="agent-programs-") as scratch:
            record = measure(compiler, options.node, source, script, Path(scratch), options.repetitions)
        if expected is not None and record["answer"] != str(expected):
            raise SystemExit(f"{name}: printed {record['answer']}, expected {expected}")
        document["programs"][name] = record
        print(name, {key: round(row["wall_ms"], 1) for key, row in record["stages"].items()},
              list(record.get("refused", {})), flush=True)
    options.output.write_text(json.dumps(document, indent=1, sort_keys=True) + "\n")


if __name__ == "__main__":
    main()
