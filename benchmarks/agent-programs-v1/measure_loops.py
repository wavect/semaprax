#!/usr/bin/env python3
"""Measure the three #3045 loops without repeatedly building each program.

All timings include fresh process startup. The first run of each program is
untimed. Rotate the first runner on successive rounds. A nonzero exit, any
output disagreement or a missing artifact invalidates the run.
"""
import argparse
import hashlib
import json
import os
import platform
import shutil
import statistics
import subprocess
import tempfile
from pathlib import Path

from measure import HERE, programs, run


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def measure(compiler, node, source, script, expected):
    def checked(command):
        row = run(command)
        if row["exit"] or row["stdout"] != expected:
            raise SystemExit(f"{command}: expected {expected}, got {row}")
        return {key: row[key] for key in ("wall_ms", "cpu_ms", "peak_bytes")}

    with tempfile.TemporaryDirectory(prefix="spx-loops-") as directory:
        native, web = (Path(directory) / name for name in ("native", "web"))
        for target, output in (("native", native), ("web", web)):
            subprocess.run([compiler, "build", source, "--target", target, "-o", output],
                           stdin=subprocess.DEVNULL, check=True, stdout=subprocess.DEVNULL)
        commands = [("native", [native]), ("wasm", [node, HERE / "wasm.mjs", web]),
                    ("node", [node, script])]
        for _, command in commands:
            checked(command)
        samples = {key: [] for key, _ in commands}
        before = os.getloadavg()
        for turn in range(3):
            for key, command in commands[turn:] + commands[:turn]:
                samples[key].append(checked(command))
        after = os.getloadavg()
        medians = {key: {metric: statistics.median(row[metric] for row in rows)
                         for metric in rows[0]} for key, rows in samples.items()}
        return dict(answer=expected, source_sha256=digest(source), js_sha256=digest(script),
                    wasm_sha256=digest(web / "app.wasm"), load_before=before, load_after=after,
                    medians=medians, samples=samples)


def main():
    names = ("byte_scan", "vector_sum", "nested_loops")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--program", choices=names, help="Measure just this loop")
    parser.add_argument("--semaprax", type=Path, required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--profile", required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    compiler = args.semaprax.resolve()
    node = shutil.which("node")
    if not node:
        raise SystemExit("Node is required")
    old = json.loads((HERE / "results/2026-12-23.json").read_text())["programs"]
    document = dict(schema="semaprax.loop-comparison.v1", compiler_sha256=digest(compiler),
                    commit=args.commit, profile=args.profile, platform=platform.platform(),
                    cpu_count=os.cpu_count(), node=subprocess.check_output([node, "--version"], text=True).strip(),
                    clang=subprocess.check_output(["clang", "--version"], text=True).splitlines()[0],
                    runner_sha256=digest(HERE / "wasm.mjs"), programs={})
    suite = programs()
    for name in ((args.program,) if args.program else names):
        key = f"native-loops-v1/{name}"
        row = measure(compiler, node, *suite[key], old[key]["answer"])
        document["programs"][name] = row
        print(name, row["medians"], flush=True)
    with args.output.open("x", encoding="utf-8") as output:
        json.dump(document, output, indent=2)
        output.write("\n")


if __name__ == "__main__":
    main()
