"""Measure fixed batches on matching programs after 64 warmup calls."""

import argparse
import json
import os
from pathlib import Path
import platform
import statistics
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from build import HERE, CASES, digest  # noqa: E402
from measure import capture, oracle  # noqa: E402

MODES = ("native", "default", "off", "on", "always")


def expected(name):
    # Compute each seed independently. No dependence on engine results.
    values = [oracle(name, k) for k in range(448)]
    return [sum(values[k : k + 64]) for k in range(0, 448, 64)]


def summarize(rows):
    elapsed = []
    warmup = []
    for row in rows:
        ready, first, second, *_, end = row["lines_ns"]
        if first > ready:
            warmup.append(first - ready)
        if second > first:
            elapsed.append((end - first) / 384)
    return dict(
        launch_ns=statistics.median(s["lines_ns"][0] for s in rows),
        warmup_ns=statistics.median(warmup) if warmup else None,
        per_call_ns=statistics.median(elapsed) if elapsed else None,
        min_ns=min(elapsed, default=None),
        max_ns=max(elapsed, default=None),
        usable=len(elapsed),
        peak_rss_bytes=max(s["peak_rss_bytes"] for s in rows),
        samples=rows,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ailang", type=Path, required=True)
    parser.add_argument("--runs", type=int, choices=range(1, 7), default=3)
    parser.add_argument("--case", choices=CASES, action="append")
    parser.add_argument(
        "--trace", action="store_true", help="separate untimed compilation logs"
    )
    args = parser.parse_args()
    tool = args.ailang.resolve(strict=True)
    identity = digest(tool)
    version = subprocess.run(
        [tool, "--version"], check=True, capture_output=True, timeout=10
    )
    results = dict(
        ailang=identity,
        version=(version.stdout + version.stderr).decode().splitlines()[:3],
        os=platform.system(),
        machine=platform.machine(),
        release=platform.release(),
        gomaxprocs=os.getenv("GOMAXPROCS"),
        cases={},
    )
    for name in args.case or CASES:
        files = [HERE / name, HERE / (name + ".spx"), HERE / (name + ".ail")]
        hashes = [digest(p) for p in files]
        build = json.loads((HERE / (name + ".build.json")).read_bytes())
        if hashes[:2] != [build["binary"], build["source"]]:
            raise ValueError("unmatched native binary")
        answers = expected(name)
        want = ("ready\n" + "".join(str(v) + "\n" for v in answers)).encode()
        record = dict(build=build, expected=answers, ailang_source=hashes[-1], lanes={})
        command = [tool, "run", "--caps", "IO", "--entry", "main", files[-1].name]
        modes = MODES[1:] if args.trace else MODES
        samples = {mode: [] for mode in modes}
        for run in range(1 if args.trace else args.runs):
            order = modes[run % len(modes) :] + modes[: run % len(modes)]
            for mode in order:
                env = os.environ.copy()
                env.pop("AILANG_COMPILE", None)
                env.pop("AILANG_COMPILE_TRACE", None)
                if mode not in ("native", "default"):
                    env["AILANG_COMPILE"] = mode
                if args.trace:
                    env["AILANG_COMPILE_TRACE"] = "1"
                    probe = subprocess.run(
                        command,
                        cwd=HERE,
                        env=env,
                        stdin=subprocess.DEVNULL,
                        capture_output=True,
                        timeout=30,
                    )
                    if probe.returncode or probe.stdout != want:
                        raise ValueError(
                            (
                                name,
                                mode,
                                probe.returncode,
                                probe.stderr[:600],
                                probe.stdout[:200],
                            )
                        )
                    record["lanes"][mode] = probe.stderr.decode().splitlines()
                else:
                    try:
                        samples[mode].append(
                            capture(
                                [files[0]] if mode == "native" else command,
                                want,
                                env=env,
                            )
                        )
                    except (ValueError, TimeoutError) as error:
                        raise RuntimeError(
                            f"{name} {mode} run {run + 1} failed"
                        ) from error
        if not args.trace:
            record["lanes"] = {mode: summarize(rows) for mode, rows in samples.items()}
        if hashes != [digest(p) for p in files] or digest(tool) != identity:
            raise ValueError("input drift")
        results["cases"][name] = record
    print(json.dumps(results, sort_keys=True, indent=2))


if __name__ == "__main__":
    main()
