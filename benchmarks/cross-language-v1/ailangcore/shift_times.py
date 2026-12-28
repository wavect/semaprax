"""Time the two prebuilt native scale.spx applications on this host."""

import argparse
import hashlib
import json
from pathlib import Path
import platform
import statistics
import subprocess
import time


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def snapshot(directories):
    source = digest(Path(__file__).with_name("scale.spx"))
    hashes = {}
    for key, path in directories.items():
        if digest(path / "app.spx") != source:
            raise ValueError(f"{key} input does not match scale.spx")
        hashes[key] = digest(path / "native")
    return dict(source_sha256=source, native_sha256=hashes)


def launch(path):
    start = time.perf_counter_ns()
    run = subprocess.run(["./native"], cwd=path, capture_output=True,
                         stdin=subprocess.DEVNULL, check=True, timeout=30)
    elapsed = time.perf_counter_ns() - start
    if run.stdout != b"100000\n" or run.stderr:
        raise ValueError("unexpected scale result")
    return elapsed


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("baseline", "candidate"):
        parser.add_argument(f"--{name}-dir", type=Path, required=True)
    args = parser.parse_args()
    dirs = dict(baseline=args.baseline_dir, candidate=args.candidate_dir)
    before = snapshot(dirs)
    times = {key: [] for key in dirs}
    for path in dirs.values():
        launch(path)
    for index in range(6):
        for key in (reversed(dirs) if index % 2 else dirs):
            times[key].append(launch(dirs[key]))
    if before != snapshot(dirs):
        raise ValueError("input or native executable changed")
    medians = {k: statistics.median(v) for k, v in times.items()}
    print(json.dumps(dict(**before, platform=platform.platform(), cpu=platform.machine(),
                          python=platform.python_version(), stdout="100000\n",
                          warmups_each=1, first="baseline", alternating=True,
                          elapsed_ns=times, median_ns=medians), indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
