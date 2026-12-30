"""Measure four matched workloads, retaining separate native and CLI timings."""

import argparse
import hashlib
import json
from pathlib import Path
import statistics
import subprocess
import time

CASES = ("linear_ascii", "suffix_ascii", "linear_mixed", "suffix_mixed")


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(argv, expected):
    start = time.monotonic_ns()
    run = subprocess.run(
        argv, capture_output=True, stdin=subprocess.DEVNULL, timeout=30, check=True
    )
    elapsed = (time.monotonic_ns() - start) / 1e6
    if run.stdout != expected or run.stderr:
        raise ValueError(f"{argv}: {run.stdout[:100]!r}, {run.stderr[:300]!r}")
    return elapsed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ailang", type=Path, required=True)
    parser.add_argument("--bin-dir", type=Path, required=True)
    parser.add_argument("--previous", type=Path, help="earlier native suffix binaries")
    args = parser.parse_args()
    tool = args.ailang.resolve(strict=True)
    data = {"ailang_sha256": digest(tool), "cases": {}}
    for case in CASES:
        native = (args.bin_dir / case).resolve(strict=True)
        ail = Path(case + ".ail")
        spx = Path(case + ".spx")
        commands = {
            "spx_native": [native],
            "ailang_run": [tool, "run", "--caps", "IO", "--entry", "main", ail],
        }
        binaries = {"native": native}
        if args.previous and case.startswith("suffix"):
            previous = (args.previous / case).resolve(strict=True)
            commands["previous_native"] = [previous]
            binaries["previous"] = previous
        obs = {name: [] for name in commands}
        for cmd in commands.values():
            run(cmd, b"2048\n")
        names = list(commands)
        for i in range(6):
            ordered = names[i % len(names) :] + names[: i % len(names)]
            if len(names) == 3 and i >= 3:
                ordered.reverse()
            for name in ordered:
                obs[name].append(run(commands[name], b"2048\n"))
        data["cases"][case] = {
            "ms": obs,
            "median_ms": {name: statistics.median(v) for name, v in obs.items()},
            "sha256": {p.name: digest(p) for p in (spx, ail)}
            | {name: digest(path) for name, path in binaries.items()},
        }
    print(json.dumps(data, sort_keys=True, indent=2))


if __name__ == "__main__":
    main()
