"""One-host wall-clock measurements for previously proved, byte-matched programs."""

import os
import platform
from statistics import median
import subprocess
import sys
import tempfile
from pathlib import Path
from time import perf_counter_ns

from common import dumps, file_sha256, sha256, strict_json
from exprc_pair import require
from independent_pair import cases
from process_proof import HERE

# Index 0 denotes the Rattle output, index 1 denotes folded SEMAPRAX.
ORDER = (0, 1, 1, 0, 1, 0, 0, 1)


def elapsed(path, expected):
    start = perf_counter_ns()
    run = subprocess.run(
        [str(path)],
        stdin=subprocess.DEVNULL,
        capture_output=True,
        cwd=path.parent,
        env={},
        timeout=5,
    )
    ns = perf_counter_ns() - start
    require(
        (run.returncode, run.stdout, run.stderr) == (0, expected, b""), "timed guest"
    )
    return ns


def measure(records, images, root, comparison):
    rows = []
    with tempfile.TemporaryDirectory(dir=root) as work:
        paths = (Path(work) / "a", Path(work) / "b")
        for index, ((name, source, answer), (original, pair)) in enumerate(
            zip(records, images, strict=True)
        ):
            require(source == original, "timed source mismatch")
            expected = f"{answer}\n".encode("ascii")
            for path, image in zip(paths, pair, strict=True):
                with path.open("xb") as file:
                    file.write(image)
                path.chmod(0o500)
                require(path.read_bytes() == image, "timed artifact changed")
            flip = index % 2
            for role in (flip, 1 - flip):
                elapsed(paths[role], expected)
            times = [elapsed(paths[role ^ flip], expected) for role in ORDER]
            for path, image in zip(paths, pair, strict=True):
                require(path.read_bytes() == image, "timed artifact changed")
                path.unlink()
            rows.append([name, *times])
    return {
        "schema": "semaprax.postfix-linux-launch.v1",
        "comparison": sha256(dumps(comparison)),
        "platform": [platform.system(), platform.release(), platform.machine()],
        "python": platform.python_version(),
        "available_cpus": len(os.sched_getaffinity(0)),
        "clock": "perf_counter_ns",
        "warmups_per_side": 1,
        "even_order": "ABBA BAAB",
        "odd_order": "BAAB ABBA",
        "samples": rows,
        "summary": summarize(records, rows),
    }


def summarize(records, rows):
    require(len(records) == len(rows) > 0, "timed inventory")
    direct, folded = [], []
    for index, ((name, _, _), row) in enumerate(zip(records, rows, strict=True)):
        require(len(row) == len(ORDER) + 1 and row[0] == name, "timed case drift")
        times = row[1:]
        require(all(type(ns) is int and ns > 0 for ns in times), "bad elapsed time")
        for role, result in enumerate((direct, folded)):
            result.append(
                median(
                    ns
                    for side, ns in zip(ORDER, times, strict=True)
                    if side ^ (index % 2) == role
                )
            )
    differences = sorted(b - a for a, b in zip(direct, folded, strict=True))
    return {
        "pairs": len(differences),
        "direct_median_ns": median(direct),
        "folded_median_ns": median(folded),
        "median_delta_ns": median(differences),
        "delta_quartiles_ns": [
            differences[len(rows) // 4],
            differences[len(rows) * 3 // 4],
        ],
        "wins": sum(d < 0 for d in differences),
        "ties": differences.count(0),
        "losses": sum(d > 0 for d in differences),
    }


def validate_observations(historical, evidence):
    require(
        historical["schema"] == "semaprax.postfix-linux-launch.v1"
        and evidence["schema"] == "semaprax.source-compiler.v1",
        "unknown observation format",
    )
    require(
        historical["even_order"] == "ABBA BAAB"
        and historical["odd_order"] == "BAAB ABBA"
        and historical["warmups_per_side"] == 1
        and historical["clock"] == "perf_counter_ns",
        "timing protocol drift",
    )
    sources = evidence["sources"]
    names = {
        "Portable.lean",
        "Independent.lean",
        "Folded.lean",
        "SourceCompiler.lean",
        "SourceDriver.lean",
        "portable.spx",
        "elf.spx",
        "folded.spx",
    }
    require(
        set(sources) == names
        and all(file_sha256(HERE / n) == sources[n] for n in names),
        "proof or encoder drift",
    )
    require(
        historical["comparison"] == sha256(dumps(evidence["comparison"])),
        "comparison drift",
    )
    summary = summarize(cases(), historical["samples"])
    require(summary == historical["summary"], "historical timing drift")
    require(
        summary["pairs"] == evidence["accepted"] == evidence["comparison"]["cases"],
        "comparison inventory",
    )
    return summary


if __name__ == "__main__":
    historical = strict_json(
        (HERE / "launch-observations.json").read_bytes(), "launches"
    )
    evidence = strict_json(
        (HERE / "source-observations.json").read_bytes(), "source replay"
    )
    summary = validate_observations(historical, evidence)
    if len(sys.argv) == 2:
        fresh = strict_json(Path(sys.argv[1]).read_bytes(), "new replay")
        require(dumps(fresh) == dumps(evidence), "source replay drift")
    print(dumps(summary).decode(), end="")
