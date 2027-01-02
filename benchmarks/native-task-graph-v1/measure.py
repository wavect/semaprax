#!/usr/bin/env python3
"""Compare ordinary sequential lowering with 1, 2 and 4 task workers.

Run with a trusted local compiler and an empty scratch directory:

    python3 -IB benchmarks/native-task-graph-v1/measure.py \\
      --compiler "$SPX" --clang "$CLANG" --scratch "$SCRATCH"

The JSON receipt on stdout holds every sample. A wrong result, a failed
process or an unexpected serial or queued route exits 1. Timing is reported and
never decides success.

The compiler has no command that prints C, so a clang wrapper keeps the unit
that `semaprax build --target native` compiles. Every arm is then built from
those bytes with the same flags. Only the task arms define SPX_TASK_WORKERS.

Times cover a fresh process including startup, output and exit. Queue and
thread counts come from separate untimed builds. Deep only uses the first
worker setting and checks that no dispatch is generated. Three rounds rotate
the selected arms, which need not balance positions completely.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import signal
import subprocess
import sys
import tempfile
import threading
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
from inputs import MAX_ITERATIONS, SHAPES, generate

WORKERS = (1, 2, 4)
ROUNDS = 3
BUILD_TIMEOUT = 300
RUN_TIMEOUT = 120
FLAGS = ("-std=c11", "-O2", "-pthread")

WRAPPER = r'''#!/bin/sh
set -eu
for arg do
  case "$arg" in
    *.c) cat "$arg" > "$TASK_GRAPH_UNIT" ;;
  esac
done
exec "$TASK_GRAPH_CLANG" "$@"
'''

# The runtime samples under its queue lock. Atomics keep the probe valid if
# that changes. pthread.h comes first so that the macro cannot rename the
# declaration of pthread_create itself.
PROBE = r'''
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
static atomic_ulong task_probe_samples, task_probe_ready, task_probe_active;
static atomic_ulong task_probe_attempts, task_probe_started;
static void task_probe_max(atomic_ulong *slot, unsigned long value) {
    unsigned long seen = atomic_load(slot);
    while (seen < value && !atomic_compare_exchange_weak(slot, &seen, value)) {}
}
static __attribute__((unused)) void task_probe_sample(unsigned long ready, unsigned long active) {
    atomic_fetch_add(&task_probe_samples, 1);
    task_probe_max(&task_probe_ready, ready);
    task_probe_max(&task_probe_active, active);
}
static __attribute__((unused)) int task_probe_create(
    pthread_t *thread, const pthread_attr_t *attributes, void *(*entry)(void *), void *argument
) {
    atomic_fetch_add(&task_probe_attempts, 1);
    int status = pthread_create(thread, attributes, entry, argument);
    if (status == 0) atomic_fetch_add(&task_probe_started, 1);
    return status;
}
static __attribute__((destructor)) void task_probe_report(void) {
    fprintf(stderr, "task-probe %lu %lu %lu %lu %lu\n",
            atomic_load(&task_probe_samples), atomic_load(&task_probe_ready),
            atomic_load(&task_probe_active), atomic_load(&task_probe_attempts),
            atomic_load(&task_probe_started));
}
#define pthread_create task_probe_create
#define SPX_TASK_QUEUE_SAMPLE(ready_count, active_count) \
    task_probe_sample((unsigned long)(ready_count), (unsigned long)(active_count))
'''


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def command(argv, what, **options):
    done = subprocess.run(list(map(str, argv)), stdin=subprocess.DEVNULL, capture_output=True,
                          text=True, errors="replace", timeout=BUILD_TIMEOUT, **options)
    require(done.returncode == 0,
            f"{what} exited {done.returncode}: {(done.stderr or done.stdout)[-2000:]}")
    return done.stdout


def run(binary):
    """One fresh process. wait4 gives the peak RSS of this child alone."""
    timed_out = threading.Event()
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        start = time.perf_counter_ns()
        child = subprocess.Popen([str(binary)], stdin=subprocess.DEVNULL, stdout=out, stderr=err)

        def expire():
            timed_out.set()
            try:
                # Popen.kill polls first and could reap the child before wait4.
                os.kill(child.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass

        timer = threading.Timer(RUN_TIMEOUT, expire)
        timer.daemon = True
        timer.start()
        try:
            _, status, usage = os.wait4(child.pid, 0)
            elapsed = time.perf_counter_ns() - start
        finally:
            timer.cancel()
        child.returncode = os.waitstatus_to_exitcode(status)
        out.seek(0)
        err.seek(0)
        stdout, stderr = (stream.read().decode(errors="replace") for stream in (out, err))
    require(not timed_out.is_set(), f"{binary.name} exceeded {RUN_TIMEOUT} seconds")
    return dict(
        exit=child.returncode, stdout=stdout, stderr=stderr, wall_ns=elapsed,
        cpu_ns=round((usage.ru_utime + usage.ru_stime) * 1e9),
        peak_rss_bytes=usage.ru_maxrss * (1 if sys.platform == "darwin" else 1024),
    )


def check(row, expected, what):
    require(row["exit"] == 0, f"{what} exited {row['exit']}: {row['stderr'][-500:]}")
    require(row["stdout"] == f"{expected}\n",
            f"{what} printed {row['stdout'][:200]!r}, expected {expected}")


def emit(compiler, env, source, unit):
    """Build once through the wrapper and keep the exact C that was compiled."""
    command([compiler, "build", source, "--target", "native", "-o", unit.with_suffix(".built")],
            f"semaprax build {source.name}", env=dict(env, TASK_GRAPH_UNIT=str(unit)))
    require(unit.is_file(), f"no C unit captured for {source.name}")
    return unit.read_text()


def instrument(text):
    header = "#include <stdint.h>\n"
    require(header in text, "emitted C has no stdint.h include")
    before, after = text.split(header, 1)
    require("SPX_TASK_QUEUE_SAMPLE" not in before and "pthread" not in before,
            "task runtime precedes the probe insertion point")
    return before + header + PROBE + after


def counters(row, workers, what, *, serial=False):
    found = re.fullmatch(r"task-probe (\d+) (\d+) (\d+) (\d+) (\d+)\n", row["stderr"])
    require(found, f"{what} has no single probe report: {row['stderr'][-500:]!r}")
    samples, ready, active, attempts, started = map(int, found.groups())
    if serial:
        require((samples, ready, active, attempts, started) == (0, 0, 0, 0, 0),
                f"{what} entered the queue or started workers")
    else:
        require(samples > 0, f"{what} dispatched no task graph")
        require(1 <= active <= workers, f"{what} had {active} active tasks for {workers} workers")
    require(started <= workers, f"{what} started {started} threads for {workers} workers")
    return dict(queue_samples=samples, max_ready=ready, max_active=active,
                pthread_create_attempts=attempts, pthread_workers_started=started)


def prepare(shape, options, env, scratch):
    """Emit, compile and check one shape. Returns its receipt and binaries."""
    case = generate(shape, options.iterations, options.deep_repetitions)
    root = scratch / shape
    root.mkdir()
    units, receipt = {}, dict(expected=case.expected, sources={}, arms={})
    for kind, text in (("sequential", case.sequential_source), ("tasks", case.task_source)):
        source, unit = root / f"{kind}.spx", root / f"{kind}.c"
        source.write_text(text)
        units[kind] = emit(options.compiler, env, source, unit)
        receipt["sources"][kind] = dict(source_sha256=sha256(source), c_sha256=sha256(unit))
    # Match generated call sites and per-scope frames, not definitions of the
    # shared runtime, which may remain in an otherwise serial translation unit.
    dispatch = "spx_status = spx_task_dispatch("
    serial_dispatch = "spx_status = spx_task_serial("
    if shape == "deep":
        require(dispatch not in units["tasks"] and serial_dispatch not in units["tasks"],
                "deep: emitted task scope still calls the queue")
        require("spx_task_frame_" not in units["tasks"] and "spx_task_graph_" not in units["tasks"],
                "deep: emitted task scope still has a frame or thunk")
        receipt["route"] = "source_order"
    else:
        require(dispatch in units["tasks"], f"{shape}: emitted C has no task dispatch")
        require(len(re.findall(r"\bspx_task_run\s*\(", units["tasks"])) >= 2,
                f"{shape}: emitted C has no spx_task_run dispatch")
        require("SPX_TASK_WORKERS" in units["tasks"], f"{shape}: emitted C ignores SPX_TASK_WORKERS")
        require("spx_task_frame_" in units["tasks"] and "spx_task_graph_" in units["tasks"],
                f"{shape}: emitted C has no task frame or thunk")
        require("SPX_TASK_QUEUE_SAMPLE" in units["tasks"], f"{shape}: emitted C has no queue sample")
        receipt["route"] = "queue"
    probe = root / "probe.c"
    probe.write_text(instrument(units["tasks"]))

    binaries = {}
    configurations = (None, options.workers[0]) if shape == "deep" else (None, *options.workers)
    for workers in configurations:
        arm = "sequential" if workers is None else ("direct" if shape == "deep" else f"workers-{workers}")
        unit = root / ("sequential.c" if workers is None else "tasks.c")
        flags = [*FLAGS, *([] if workers is None else [f"-DSPX_TASK_WORKERS={workers}"])]
        binary = root / arm
        command([options.clang, *flags, unit, "-o", binary], f"clang {shape} {arm}", env=env)
        binaries[arm] = binary
        row = run(binary)
        check(row, case.expected, f"{shape} {arm}")
        require(not row["stderr"], f"{shape} {arm} wrote to stderr")
        receipt["arms"][arm] = record = dict(flags=flags, workers=workers, samples=[])
        if workers is not None:
            what = f"{shape} {arm} probe"
            observed = root / f"{arm}-probe"
            command([options.clang, *flags, probe, "-o", observed], f"clang {what}", env=env)
            row = run(observed)
            check(row, case.expected, what)
            record["instrumented"] = counters(row, workers, what, serial=shape == "deep")
    return receipt, binaries


def measure(options, receipt):
    options.compiler = options.compiler.resolve(strict=True)
    # Keep the given name: clang may be a symlink that selects its own mode.
    options.clang = options.clang.absolute()
    require(options.clang.is_file(), "--clang is not a file")
    scratch = options.scratch.resolve(strict=True)
    require(scratch.is_dir() and not any(scratch.iterdir()), "--scratch must be an empty directory")
    require(os.pathsep not in str(scratch), "--scratch cannot contain a PATH separator")

    tools, temporary = scratch / "bin", scratch / "tmp"
    tools.mkdir()
    temporary.mkdir()
    wrapper = tools / "clang"
    wrapper.write_text(WRAPPER)
    wrapper.chmod(0o700)
    env = dict(os.environ, PATH=f"{tools}{os.pathsep}{os.environ.get('PATH', os.defpath)}",
               TASK_GRAPH_CLANG=str(options.clang), CLANG=str(wrapper), TMPDIR=str(temporary), LC_ALL="C")
    receipt["host"] = dict(
        platform=platform.platform(), machine=platform.machine(), cpu_count=os.cpu_count(),
        python=platform.python_version(), load_average=os.getloadavg(),
        clang=command([options.clang, "--version"], "clang --version", env=env).splitlines()[0],
    )
    receipt["compiler_sha256"] = sha256(options.compiler)

    binaries = {}
    shapes = (options.shape,) if options.shape else SHAPES
    for shape in shapes:
        receipt["shapes"][shape], binaries[shape] = prepare(shape, options, env, scratch)
    for turn in range(ROUNDS):
        for shape in shapes[turn % len(shapes):] + shapes[:turn % len(shapes)]:
            record = receipt["shapes"][shape]
            arms = tuple(binaries[shape])
            shift = turn % len(arms)
            for position, arm in enumerate(arms[shift:] + arms[:shift]):
                row = run(binaries[shape][arm])
                what = f"{shape} {arm} round {turn}"
                check(row, record["expected"], what)
                require(not row["stderr"], f"{what} wrote to stderr")
                record["arms"][arm]["samples"].append(dict(
                    round=turn, position=position,
                    **{key: row[key] for key in ("wall_ns", "cpu_ns", "peak_rss_bytes")}))
    receipt["host"]["load_average_after"] = os.getloadavg()


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--compiler", type=Path, required=True, help="built semaprax executable")
    parser.add_argument("--clang", type=Path, required=True, help="clang executable")
    parser.add_argument("--scratch", type=Path, required=True, help="existing empty directory")
    parser.add_argument("--iterations", type=int, default=200000,
                        help=f"steps per ordinary leaf, 1..{MAX_ITERATIONS} (default: 200000)")
    parser.add_argument("--shape", choices=SHAPES, help="measure only one shape")
    parser.add_argument("--workers", type=int, choices=WORKERS, action="append",
                        help="worker configuration to measure; repeat to select several")
    parser.add_argument("--deep-repetitions", type=int, default=1,
                        help="feed each deep result into the next chain, only with --shape deep")
    options = parser.parse_args()
    if options.deep_repetitions != 1 and options.shape != "deep":
        parser.error("--deep-repetitions requires --shape deep")
    options.workers = tuple(options.workers or WORKERS)
    if len(set(options.workers)) != len(options.workers):
        parser.error("--workers values must be distinct")
    receipt = dict(
        schema="semaprax.native-task-graph.v2", iterations=options.iterations, rounds=ROUNDS,
        deep_repetitions=options.deep_repetitions,
        scope="fresh process including startup, output and exit; no speed claim", shapes={})
    try:
        measure(options, receipt)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        receipt.update(complete=False, failure=str(error))
    else:
        receipt["complete"] = True
    print(json.dumps(receipt, indent=2, sort_keys=True))
    return 0 if receipt["complete"] else 1


if __name__ == "__main__":
    sys.exit(main())
