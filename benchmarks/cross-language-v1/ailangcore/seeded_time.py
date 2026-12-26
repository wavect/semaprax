"""Measure one trusted seeded_sum Web package. All elapsed times are nanoseconds.

Build and fresh-Node clocks include process creation, I/O and exit. The latter
includes reading the request, loading the bindings, authentication, setup and
one checked call. Engine clocks use already seen bytes and real linked imports.
Reused batches include JS binding dispatch and per-result checks.
"""

import argparse
import json
from pathlib import Path
import platform
import shutil
import statistics
import sys
import tempfile
from time import perf_counter_ns

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import seeded_sum as seed  # noqa: E402

DRIVER = HERE / "seeded_time.mjs"
SAMPLES = 7
BATCH = 128
PROBES = ((255, seed.DIRECT_BOUND), (255, seed.DIRECT_BOUND + 1), (256, seed.MAX), seed.RECOVER)


def study(work, args):
    files = [Path(__file__), DRIVER, Path(seed.__file__), seed.SOURCE, args.node, args.compiler]

    def snapshot():
        return {p.name: seed.pin(p) for p in files}

    hashes = snapshot()
    version = seed.invoke(work, args.compiler, "version", "--json")
    seed.require(version["exit"] == 0 and not version["stderr"], version)
    (work / "probe.spx").write_bytes(seed.SOURCE.read_bytes())
    start = perf_counter_ns()
    build = seed.invoke(work, args.compiler, "build", "probe.spx", "--target", "web",
                        "--export", "lib.down", "-o", "pkg")
    generation = perf_counter_ns() - start
    seed.check(build, 0, "built web package pkg\n")

    def package():
        return {p.name: seed.pin(p) for p in (work / "pkg").iterdir()}

    artifacts = package()
    probes = [[str(x), str(base), seed.oracle(x, base, main=False)] for x, base in PROBES]
    data = seed.encode(dict(probes=probes, samples=SAMPLES, batch=BATCH))
    run = seed.invoke(work, args.node, DRIVER, "study", data=data)
    seed.require(run["exit"] == 0 and not run["stderr"], run)
    report = json.loads(run["stdout"])
    seed.require(report["results"] == [p[2] for p in probes], "wrong boundary behavior")
    times = {key: report.pop(key) for key in ("compile_ns", "instantiate_ns", "reused_batch_ns")}
    times["new_process_ns"] = []
    for i in range(-1, SAMPLES):
        start = perf_counter_ns()
        once = seed.invoke(work, args.node, DRIVER, "once", data=data)
        elapsed = perf_counter_ns() - start
        seed.check(once, 0, probes[0][2] + "\n")
        if i >= 0:
            times["new_process_ns"].append(elapsed)
    for values in times.values():
        seed.require(len(values) == SAMPLES and all(type(t) is int and t > 0 for t in values), values)
    seed.require(snapshot() == hashes and package() == artifacts and
                 seed.pin(work / "probe.spx") == hashes[seed.SOURCE.name], "input drift")
    return dict(schema="semaprax.seeded-time.v1", platform=platform.platform(),
                python=platform.python_version(), compiler=json.loads(version["stdout"]),
                files=hashes, package=artifacts, probes=probes, timed_arguments=probes[0][:2],
                generation_ns=generation, samples=times, warmups_per_series=1,
                calls_per_reused_batch=BATCH, engine_bytes_already_seen=True,
                medians={k: statistics.median(v) for k, v in times.items()}, **report)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--node", type=Path, default=shutil.which("node"))
    args = parser.parse_args()
    seed.require(all(p and p.is_absolute() for p in vars(args).values()), "need absolute paths")
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        sys.stdout.buffer.write(seed.encode(study(Path(root), args)))
