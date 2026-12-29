"""Measure identical checked trigonometric loops from two SEMAPRAX builds.

Run "python3 scripts/opt3530.py prepare DIR before /path/to/old/semaprax"
and the same with "after" and the new compiler. Use a fresh shared DIR.
Run "python3 scripts/opt3530.py compare DIR" on the same host.
"""

import argparse
import json
from pathlib import Path
import statistics
import subprocess
import time

OPS = ("sin", "cos", "tan")
INPUTS = ("0.5", "1.0", "3.0", "4.5", "1000000.0", "1.0e22")
LABELS = ("before", "after")
TURNS = 1_000_000


def source(op):
    return f"""module timing.angles;
permit {{ process.stdout.write }}
@id("cost")
fn cost(x: f64) -> f64 {{ f64_{op}(x) }}
@id("main")
fn main() -> i64 uses {{ process.stdout.write }}
{{
    let mut x = 1.0;
    let mut i = 0;
    while i < {TURNS} {{
        x = f64_{op}(x) * 0.5 + 0.3;
        i = i + 1;
    }}
    println(string_format("{{}}", x));
    0
}}
"""


def prepare(directory, label, compiler):
    directory.mkdir(parents=True, exist_ok=True)
    for op in OPS:
        path = directory / f"{op}.spx"
        if not path.exists():
            path.write_text(source(op), encoding="utf-8")
        if path.read_bytes() != source(op).encode():
            raise ValueError(f"fixture mismatch for {op}")
        binary = directory / f"{label}-{op}"
        subprocess.run([compiler, "build", path, "--target", "native", "-o", binary], check=True)
        for arg in INPUTS:
            result = subprocess.check_output([
                compiler, "interpret", path, "--function", "cost", "--arg", arg, "--failure-site"
            ])
            with (directory / f"{label}-{op}-{arg}.json").open("xb") as record:
                record.write(result)


def compare(directory):
    for op in OPS:
        if (directory / f"{op}.spx").read_bytes() != source(op).encode():
            raise ValueError(f"fixture mismatch for {op}")
        for arg in INPUTS:
            a, b = [json.loads((directory / f"{label}-{op}-{arg}.json").read_bytes())
                    for label in LABELS]
            if (a["outcome"]["kind"] != "returned" or a["outcome"]["type"] != "f64"
                    or any(a[key] != b[key] for key in ("arguments", "outcome", "source"))):
                raise ValueError(f"unmatched interpreter result for {op}({arg})")
            print(op, arg, "steps", a["steps_used"], b["steps_used"])
        timings = {label: [] for label in LABELS}
        expected = None
        # Warm each executable once. Alternate order within the timed pairs.
        for pair in range(-1, 10):
            for label in LABELS[::1 if pair % 2 == 0 else -1]:
                binary = directory / f"{label}-{op}"
                start = time.perf_counter_ns()
                result = subprocess.check_output([binary])
                elapsed = time.perf_counter_ns() - start
                if not result.strip() or (expected is not None and result != expected):
                    raise ValueError(f"unmatched native output for {op}")
                expected = result
                if pair >= 0:
                    timings[label].append(elapsed / TURNS)
        print(op, "output", expected.decode().strip())
        for label, series in timings.items():
            print(label, "ns/turn including process launch", statistics.median(series), series)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    commands = cli.add_subparsers(dest="action", required=True)
    build = commands.add_parser("prepare")
    build.add_argument("directory", type=Path)
    build.add_argument("label", choices=LABELS)
    build.add_argument("compiler")
    commands.add_parser("compare").add_argument("directory", type=Path)
    args = cli.parse_args()
    if args.action == "prepare":
        prepare(args.directory.resolve(), args.label, args.compiler)
    else:
        compare(args.directory.resolve())
