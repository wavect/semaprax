"""Measure the same preview executable with and without concurrent setup."""

import argparse
import hashlib
from pathlib import Path
from statistics import median
import subprocess
import sys
import tempfile
from time import perf_counter_ns

sys.path.insert(0, str(Path(__file__).resolve().parent))
import startup_cost as cost
from startup_cost import GRAPH, require, same

MODES = {"serial": "--preview-worker-serial", "parallel": "--preview-worker"}
ORDERS = [list(MODES), list(reversed(MODES))] * 5


def file_hash(path):
    with path.open("rb") as stream:
        return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()


def measure(compiler, scratch):
    # Input is EOF. Both modes perform the same fixed checks. Each process
    # must send exactly one readiness line and then exit successfully.
    require(
        compiler.is_absolute() and scratch.is_absolute() and scratch.is_dir(),
        "absolute paths required",
    )
    before = file_hash(compiler)
    rows = []
    for order in ORDERS:
        times = {}
        for name in order:
            with tempfile.TemporaryDirectory(dir=scratch) as root:
                start = perf_counter_ns()
                proc = subprocess.run(
                    [compiler, MODES[name]],
                    input=b"",
                    capture_output=True,
                    cwd=root,
                    env={"LC_ALL": "C"},
                    timeout=60,
                )
                times[name] = perf_counter_ns() - start
                require(
                    proc.returncode == 0
                    and proc.stdout == b"ready\n"
                    and not proc.stderr
                    and not list(Path(root).iterdir()),
                    "unexpected worker response",
                )
        rows.append(dict(order=order, times_ns=times))
    same(before, file_hash(compiler), "worker changed")
    return dict(
        schema="semaprax.worker-startup.v1",
        compiler=before,
        source=file_hash(GRAPH / "preview_worker.rs"),
        timer=file_hash(Path(__file__)),
        rows=rows,
        summary=summary(rows),
    )


def summary(rows):
    require(type(rows) is list and len(rows) == len(ORDERS), "missing rotation")
    for row, order in zip(rows, ORDERS, strict=True):
        same(row["order"], order, "unexpected rotation")
        values = row["times_ns"]
        require(
            type(values) is dict
            and set(values) == set(MODES)
            and all(type(t) is int and 0 < t < 61_000_000_000 for t in values.values()),
            "invalid startup duration",
        )
    times = [row["times_ns"] for row in rows]
    return dict(
        median_ns={k: median(t[k] for t in times) for k in MODES},
        median_paired_delta_ns=median(t["parallel"] - t["serial"] for t in times),
        parallel_first=sum(t["parallel"] < t["serial"] for t in times),
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    args = parser.parse_args()
    try:
        sys.stdout.buffer.write(cost.encode(measure(args.compiler, args.scratch)))
    except (ValueError, OSError, subprocess.TimeoutExpired) as exc:
        sys.exit(f"trial refused: {exc}")
