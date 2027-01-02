"""Measure checked readable projects against a canonical check and restoration."""

import argparse
import hashlib
import json
from pathlib import Path
import platform
import shutil
import statistics
import subprocess
import tempfile
import time

EXAMPLES = ("indexed-updates", "analytics-pipeline-project", "config-validator-project")


def snapshot(root):
    result = {}
    for path in sorted(root.rglob("*")):
        if path.is_symlink():
            raise ValueError(f"unexpected symlink {path}")
        if path.is_file():
            stat = path.stat()
            result[str(path.relative_to(root))] = (
                path.read_bytes(),
                stat.st_ino,
                stat.st_mtime_ns,
            )
    return result


def contents(files):
    return {path: data[0] for path, data in files.items()}


def sample(compiler, root, direct):
    start = snapshot(root)
    previous = start
    rewritten = elapsed = 0
    calls = (
        (("check", "--readable", "--json"),)
        if direct
        else (("fmt",), ("check", "--json"), ("fmt", "--readable"))
    )
    for command, *flags in calls:
        args = (
            [compiler, command, *flags, "."]
            if command == "fmt"
            else [compiler, command, ".", *flags]
        )
        begin = time.perf_counter_ns()
        child = subprocess.run(args, cwd=root, capture_output=True, timeout=60)
        elapsed += time.perf_counter_ns() - begin
        if child.returncode:
            raise ValueError(
                (root.name, args[1:], child.stdout[:512], child.stderr[:512])
            )
        if command == "check":
            checked = (child.stdout, child.stderr)
        current = snapshot(root)
        if current.keys() != previous.keys():
            raise ValueError("project file inventory changed")
        if command == "check" and previous != current:
            raise ValueError("check rewrote a project file")
        rewritten += sum(
            len(state[0]) for name, state in current.items() if previous[name] != state
        )
        previous = current
    if contents(previous) != contents(start):
        raise ValueError("canonical workflow did not restore the readable source")
    return checked, (len(calls), rewritten, elapsed / 1e6)


def measure(compiler, root):
    subprocess.run(
        [compiler, "fmt", "--readable", "."],
        cwd=root,
        check=True,
        capture_output=True,
        timeout=60,
    )
    timing = {"canonical_round_trip": [], "readable_check": []}
    reference = None
    costs = {}
    for i in range(4):
        for direct in (bool(i % 2), not bool(i % 2)):
            mode = "readable_check" if direct else "canonical_round_trip"
            answer, (calls, rewritten, elapsed) = sample(compiler, root, direct)
            if reference is None:
                reference = answer
            if answer != reference:
                raise ValueError("different check output or diagnostics")
            if costs.setdefault(mode, (calls, rewritten)) != (calls, rewritten):
                raise ValueError("varying file writes")
            timing[mode].append(elapsed)
    verified = json.loads(reference[0])
    if verified["status"] != "verified" or not costs["canonical_round_trip"][1]:
        raise ValueError("expected an accepted project with a layout change")
    return dict(
        revision=verified["revision"],
        modes={
            name: dict(
                calls=costs[name][0],
                bytes_rewritten=costs[name][1],
                elapsed_ms=times,
                median_ms=statistics.median(times),
            )
            for name, times in timing.items()
        },
    )


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--semaprax", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    compiler = args.semaprax.resolve()
    rows = {}
    with tempfile.TemporaryDirectory(dir=args.scratch.resolve()) as tmp:
        for name in EXAMPLES:
            root = Path(tmp) / name
            shutil.copytree(
                Path("examples") / name,
                root,
                symlinks=True,
                ignore=shutil.ignore_patterns("target", ".git"),
            )
            snapshot(root)
            rows[name] = measure(compiler, root)
    print(
        json.dumps(
            dict(
                platform=platform.platform(),
                examples=rows,
                compiler_sha256=hashlib.sha256(compiler.read_bytes()).hexdigest(),
            ),
            indent=2,
        )
    )


if __name__ == "__main__":
    main()
