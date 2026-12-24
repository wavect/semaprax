#!/usr/bin/env python3
"""Compare generated native loops with hand-written C on this machine.

Every program is built three ways: by the given compiler, from the matching C
with the same checks, and from plain C. Runs are interleaved so that other load
reaches every variant alike. macOS reports retired instructions, which hardly
move with load; elsewhere only user CPU time is shown.
"""

import argparse
import os
import platform
import re
import statistics
import subprocess
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
FLAGS = ["-std=c11", "-O2", "-Wall", "-Wextra", "-Werror"]


def run(command):
    """Run once; return stdout, user seconds and retired instructions."""
    if platform.system() == "Darwin":
        done = subprocess.run(["/usr/bin/time", "-l", *command], capture_output=True, text=True)
        if done.returncode:
            raise SystemExit(f"{command} failed:\n{done.stderr}")
        found = re.search(r"(\d+)\s+instructions retired", done.stderr)
        instructions = int(found[1]) if found else None
        user = float(re.search(r"([\d.,]+) user", done.stderr)[1].replace(",", "."))
        return done.stdout.strip(), user, instructions
    before = os.times().children_user
    done = subprocess.run(command, capture_output=True, text=True, check=True)
    return done.stdout.strip(), os.times().children_user - before, None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--semaprax", action="append", required=True, metavar="[LABEL=]PATH",
                        help="compiler to measure; repeat it to compare two")
    parser.add_argument("--repetitions", type=int, default=9)
    parser.add_argument("--only", action="append", help="program name; repeatable")
    options = parser.parse_args()
    compilers = [item.split("=", 1) if "=" in item else ["generated", item] for item in options.semaprax]
    programs = [p.stem for p in sorted((HERE / "programs").glob("*.spx"))
                if not options.only or p.stem in options.only]
    with tempfile.TemporaryDirectory() as scratch:
        runs = {}
        for name in programs:
            source = HERE / "c" / f"{name}.c"
            for label, compiler in compilers:
                output = Path(scratch, f"{name}-{label}")
                subprocess.run([compiler, "build", HERE / "programs" / f"{name}.spx", "-o", output],
                               check=True, stdout=subprocess.DEVNULL)
                runs[name, label] = [output]
            for label, extra in ("checked C", ["-DCHECKED"]), ("plain C", []):
                output = Path(scratch, f"{name}-{label.replace(' ', '-')}")
                subprocess.run(["clang", *FLAGS, *extra, source, "-o", output], check=True)
                runs[name, label] = [output]
        samples = {key: [] for key in runs}
        outputs = {}
        for _ in range(options.repetitions):
            for (name, label), command in runs.items():
                printed, user, instructions = run(command)
                if outputs.setdefault(name, printed) != printed:
                    raise SystemExit(f"{name}: {label} printed {printed}, expected {outputs[name]}")
                samples[name, label].append((user, instructions))
    print("| Program | Variant | Instructions (millions, median) | Spread | User CPU ms (median) | min to max |")
    print("| --- | --- | ---: | ---: | ---: | ---: |")
    for (name, label), values in samples.items():
        users = [1000 * user for user, _ in values]
        counts = [count for _, count in values if count is not None]
        middle = statistics.median(counts) if counts else 0
        shown = f"{middle / 1e6:,.0f}" if counts else "n/a"
        spread = f"{100 * (max(counts) - min(counts)) / middle:.2f}%" if counts else "n/a"
        print(f"| {name} | {label} | {shown} | {spread} | {statistics.median(users):.0f} "
              f"| {min(users):.0f} to {max(users):.0f} |")


if __name__ == "__main__":
    main()
