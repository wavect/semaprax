#!/usr/bin/env python3
"""Compare recursive split workers with sequential SEMAPRAX and pinned Bend.

Run with trusted local tools and an empty scratch directory:

    python3 -IB benchmarks/native-split-v1/measure.py \\
      --compiler "$SPX" --clang "$CLANG" --bun "$BUN" \\
      --bend "$BEND_CHECKOUT" --scratch "$SCRATCH"

The JSON receipt on stdout holds every sample. A wrong result, a timeout, a
failed process or a mislabelled arm exits 1. Timing never decides success.

Every sample, cold or warm, is one fresh process and includes startup, output
and exit. Cold is the first start of a new copy of the executable. The copy
probably leaves its bytes in the page cache, so this is not a cold disk. Warm
samples restart an executable that has already run. No sample measures
repeated calls inside one process.

Worker counts come from separate untimed builds. Stack figures are static
per-function frames of the timed objects, not observed stack depth.
"""

import argparse
import importlib.util
import json
import os
from pathlib import Path
import platform
import re
import shutil
import statistics
import subprocess
import sys

HERE = Path(__file__).resolve().parent


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


# Both benchmarks have an inputs.py, so this one needs a distinct module name.
inputs = load("native_split_inputs", HERE / "inputs.py")
task = load("native_task_graph_measure", HERE.parent / "native-task-graph-v1/measure.py")
require = task.require

BEND = "6dda2093ab084e21529e1906b3d0e55b8b5ebe50"
DEPTH = 4
CASES = {
    "balanced-1000": (1000, False),
    "balanced-500000": (500000, False),
    "skewed-200000": (200000, True),
}
WORKERS = (1, 2, 4)
# Arm name to (translation unit, workers).
ARMS = {
    "sequential": ("sequential", None),
    **{f"split-{n}": ("split", n) for n in WORKERS},
    **{f"bend-{n}": ("bend", n) for n in WORKERS},
}
ROUNDS = 3
FLAGS = ("-std=c11", "-O3", "-pthread")
LIBRARIES = ("-lm",)
METRICS = ("wall_ns", "cpu_ns", "peak_rss_bytes")

SPLIT_PROBE = r'''
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
static atomic_ulong split_probe_samples, split_probe_workers, split_probe_rights;
static atomic_ulong split_probe_attempts, split_probe_created;
static __attribute__((unused)) void split_probe_max(atomic_ulong *slot, unsigned long value) {
    unsigned long seen = atomic_load(slot);
    while (seen < value && !atomic_compare_exchange_weak(slot, &seen, value)) {}
}
static __attribute__((unused)) int split_probe_create(
    pthread_t *thread, const pthread_attr_t *attributes, void *(*entry)(void *), void *argument
) {
    atomic_fetch_add(&split_probe_attempts, 1);
    int status = pthread_create(thread, attributes, entry, argument);
    if (status == 0) atomic_fetch_add(&split_probe_created, 1);
    return status;
}
static __attribute__((destructor)) void split_probe_report(void) {
    fprintf(stderr, "split-probe %lu %lu %lu %lu %lu\n",
            atomic_load(&split_probe_samples), atomic_load(&split_probe_workers),
            atomic_load(&split_probe_rights), atomic_load(&split_probe_attempts),
            atomic_load(&split_probe_created));
}
#define SPX_SPLIT_CREATE split_probe_create
#define SPX_SPLIT_SAMPLE(started, outstanding) \
    (atomic_fetch_add(&split_probe_samples, 1), \
     split_probe_max(&split_probe_workers, (unsigned long)(started)), \
     split_probe_max(&split_probe_rights, (unsigned long)(outstanding)))
'''

BEND_CREATE = ('if (pthread_create(&tid, NULL, pool_work, (void*)(uintptr_t)w)) '
               '{\n      err_fail("pthread_create");\n    }')
BEND_FINISH = "io_loop(corpus_setup(why == NULL, thr, mem));\n  io_sync();"


def replace_once(text, old, new):
    require(text.count(old) == 1, f"expected exactly one {old!r} in generated C")
    return text.replace(old, new)


def instrument_split(text):
    header = "#include <stdint.h>\n"
    require(header in text, "emitted C has no stdint.h include")
    before, after = text.split(header, 1)
    require("pthread" not in before and "SPX_SPLIT" not in before,
            "split runtime precedes the probe insertion point")
    return before + header + SPLIT_PROBE + after


def instrument_bend(text):
    """Count successful pool threads. The declaration needs no header, so it
    cannot disturb the feature macros at the top of the generated unit."""
    text = replace_once(text, BEND_CREATE, BEND_CREATE +
                        " else { __atomic_fetch_add(&split_probe_created, 1UL, __ATOMIC_SEQ_CST); }")
    text = replace_once(text, BEND_FINISH, BEND_FINISH +
                        ' fprintf(stderr, "bend-probe %lu\\n",'
                        " __atomic_load_n(&split_probe_created, __ATOMIC_SEQ_CST));")
    return "static unsigned long split_probe_created;\n" + text


def counters(kind, row, workers, what):
    report = row["stderr"]
    if kind == "bend":
        found = re.fullmatch(r"bend-probe (\d+)\n", report)
        require(found, f"{what} has no single probe report: {report[-500:]!r}")
        created = int(found[1])
        require(created <= workers and (workers == 1 or created >= 1),
                f"{what} created {created} pool threads for {workers} workers")
        return dict(pool_threads_created=created)
    found = re.fullmatch(r"split-probe (\d+) (\d+) (\d+) (\d+) (\d+)\n", report)
    require(found, f"{what} has no single probe report: {report[-500:]!r}")
    samples, started, rights, attempts, created = map(int, found.groups())
    require(started <= workers and created < workers,
            f"{what} started {started} workers and {created} threads for {workers} workers")
    # Otherwise this arm would time the serial fallback under another name.
    require(workers == 1 or (created >= 1 and rights >= 1), f"{what} never forked a subtree")
    return dict(samples=samples, max_workers_including_caller=started,
                max_outstanding_rights=rights, pthread_create_attempts=attempts,
                threads_created=created)


def stack_usage(path):
    """Clang writes location:function, bytes and kind separated by tabs."""
    frames = []
    for line in path.read_text().splitlines():
        location, size, kind = line.split("\t")
        frames.append(dict(function=location.rsplit(":", 1)[-1], bytes=int(size), kind=kind))
    require(frames, f"no stack usage in {path.name}")
    frames.sort(key=lambda frame: (-frame["bytes"], frame["function"]))
    named = re.compile(r"split|tree|fold|walk|pool_work", re.IGNORECASE)
    return dict(functions=len(frames), largest=frames[:5],
                non_static=sum(frame["kind"] != "static" for frame in frames),
                relevant=[frame for frame in frames if named.search(frame["function"])][:20])


def execute(binary, workers, expected, what):
    # The shared runner inherits the environment. Only Bend reads BENDRTS.
    os.environ["BENDRTS"] = f"--threads {workers or 1} --gpu off"
    row = task.run(binary)
    task.check(row, expected, what)
    return row


def prepare(name, options, env, scratch):
    steps, skewed = CASES[name]
    expected = inputs.expected(DEPTH, steps, skewed)
    root = scratch / name
    root.mkdir()
    receipt = dict(depth=DEPTH, steps=steps, skewed=skewed, expected=expected, units={}, arms={})
    units, binaries = {}, {}
    for kind in ("sequential", "split", "bend"):
        language = "bend" if kind == "bend" else "semaprax"
        source = root / f"{kind}.{'bend' if kind == 'bend' else 'spx'}"
        unit = root / f"{kind}.c"
        source.write_text(getattr(inputs, language)(DEPTH, steps, skewed, kind != "sequential"))
        if kind == "bend":
            task.command([options.bun, "--no-install", options.bend / "bend2/main.ts",
                          source.name, "-o", unit.name], f"Bend emission {name}", cwd=root, env=env)
            require(unit.is_file(), f"Bend emitted no C for {name}")
            text = unit.read_text()
        else:
            # Only this build may find the capturing wrapper on PATH.
            text = task.emit(options.compiler, dict(env, PATH=options.wrapped_path), source, unit)
            calls = len(re.findall(r"\bspx_split_dispatch\s*\(", text))
            require(calls >= 2 if kind == "split" else calls == 0,
                    f"{name} {kind}: unexpected split dispatch in emitted C")
        units[kind] = text
        record = receipt["units"][kind] = dict(
            source_sha256=task.sha256(source), c_sha256=task.sha256(unit))
        if kind != "bend":
            # Recognized folds finish in logarithmic time, so steps then says
            # little about the work in a leaf.
            record["affine_countdowns"] = len(re.findall(r"/\* \w+ affine countdown \*/", text))
            require(not record["affine_countdowns"], f"{name}: leaf collapsed")
        if kind == "split":
            require("SPX_SPLIT_SAMPLE" in text and "SPX_SPLIT_CREATE" in text,
                    f"{name}: emitted C has no split probe hooks")
            record["defaults"] = dict(re.findall(
                r"#\s*define (SPX_SPLIT_(?:FRONTIER|CUTOFF)) (\w+)", text))

    for kind, rewrite in (("split", instrument_split), ("bend", instrument_bend)):
        (root / f"{kind}-probe.c").write_text(rewrite(units[kind]))

    for arm, (kind, workers) in ARMS.items():
        what = f"{name} {arm}"
        flags = [*FLAGS, *([f"-DSPX_TASK_WORKERS={workers}"] if kind == "split" else [])]
        compiled, binary = root / f"{arm}.o", root / arm
        task.command([options.clang, *flags, "-fstack-usage", "-c", root / f"{kind}.c",
                      "-o", compiled], f"clang {what}", cwd=root, env=env)
        task.command([options.clang, *flags, compiled, *LIBRARIES, "-o", binary],
                     f"link {what}", cwd=root, env=env)
        row = execute(binary, workers, expected, what)
        require(not row["stderr"], f"{what} wrote to stderr")
        binaries[arm] = binary
        record = receipt["arms"][arm] = dict(
            unit=kind, workers=workers, flags=[*flags, *LIBRARIES],
            static_stack=stack_usage(compiled.with_suffix(".su")), cold=[], warm=[])
        if workers is not None:
            probe = root / f"{arm}-probe"
            task.command([options.clang, *flags, root / f"{kind}-probe.c", *LIBRARIES,
                          "-o", probe], f"clang {what} probe", cwd=root, env=env)
            row = execute(probe, workers, expected, f"{what} probe")
            record["observed_workers"] = counters(kind, row, workers, f"{what} probe")
    return receipt, binaries


def sample(receipt, binaries):
    names, arms = list(CASES), list(ARMS)
    for phase in ("cold", "warm"):
        for turn in range(ROUNDS):
            # Rotation varies the order without balancing it completely.
            for name in names[turn:] + names[:turn]:
                record = receipt["cases"][name]
                shift = turn * 2 % len(arms)
                for position, arm in enumerate(arms[shift:] + arms[:shift]):
                    binary = binaries[name][arm]
                    if phase == "cold":
                        binary = Path(shutil.copy(binary, binary.with_name(f"{arm}-cold-{turn}")))
                    what = f"{name} {arm} {phase} round {turn}"
                    row = execute(binary, ARMS[arm][1], record["expected"], what)
                    require(not row["stderr"], f"{what} wrote to stderr")
                    record["arms"][arm][phase].append(dict(
                        round=turn, position=position, **{key: row[key] for key in METRICS}))


def summarize(receipt):
    for record in receipt["cases"].values():
        for phase in ("cold", "warm"):
            for row in record["arms"].values():
                row[f"{phase}_summary"] = {
                    key: dict(min=min(values), median=statistics.median(values), max=max(values))
                    for key in METRICS for values in [[s[key] for s in row[phase]]]}
            medians = {arm: row[f"{phase}_summary"]["wall_ns"]["median"]
                       for arm, row in record["arms"].items()}
            base = medians["sequential"]
            record[f"{phase}_comparison"] = dict(
                wall_ratio_to_sequential={arm: round(value / base, 4)
                                          for arm, value in medians.items()},
                slower_than_sequential=[arm for arm, value in medians.items() if value > base])
    balanced = sorted((steps, name) for name, (steps, skewed) in CASES.items() if not skewed)
    # Only the tested sizes can appear. null means no tested size was faster.
    receipt["crossover"] = {
        phase: {arm: next((steps for steps, name in balanced
                           if receipt["cases"][name][f"{phase}_comparison"]
                           ["wall_ratio_to_sequential"][arm] < 1), None)
                for arm in ARMS if arm != "sequential"}
        for phase in ("cold", "warm")}


def check_bend(options, env):
    git = ["git", "-C", options.bend]
    head = task.command([*git, "rev-parse", "HEAD"], "Bend revision", env=env).strip()
    dirty = task.command([*git, "status", "--porcelain", "--untracked-files=all", "--", "bend2"],
                         "Bend status", env=env)
    require(head == BEND and not dirty, f"--bend must be a clean checkout of {BEND}")


def measure(options, receipt):
    for name in ("compiler", "bun", "bend"):
        setattr(options, name, getattr(options, name).resolve(strict=True))
    # Keep the given name: clang may be a symlink that selects its own mode.
    options.clang = options.clang.absolute()
    require(options.clang.is_file(), "--clang is not a file")
    require((options.bend / "bend2/main.ts").is_file(), "--bend has no bend2/main.ts")
    scratch = options.scratch.resolve(strict=True)
    require(scratch.is_dir() and not any(scratch.iterdir()), "--scratch must be an empty directory")
    require(os.pathsep not in str(scratch), "--scratch cannot contain a PATH separator")

    tools, temporary = scratch / "bin", scratch / "tmp"
    tools.mkdir()
    temporary.mkdir()
    wrapper = tools / "clang"
    wrapper.write_text(task.WRAPPER)
    wrapper.chmod(0o700)
    path = os.environ.get("PATH", os.defpath)
    options.wrapped_path = f"{tools}{os.pathsep}{path}"
    env = dict(os.environ, PATH=path, TASK_GRAPH_CLANG=str(options.clang), LC_ALL="C",
               HOME=str(temporary), TMPDIR=str(temporary), XDG_CACHE_HOME=str(temporary),
               CLANG_MODULE_CACHE_PATH=str(temporary / "modules"),
               BUN_INSTALL_CACHE_DIR=str(temporary / "bun-cache"),
               BEND_NO_TELEMETRY="1", GIT_OPTIONAL_LOCKS="0")
    check_bend(options, env)
    receipt["host"] = dict(
        platform=platform.platform(), machine=platform.machine(), cpu_count=os.cpu_count(),
        python=platform.python_version(), load_average=os.getloadavg(),
        clang=task.command([options.clang, "--version"], "clang --version", env=env).splitlines()[0],
        bun=task.command([options.bun, "--version"], "bun --version", env=env).strip())
    receipt["compiler_sha256"] = task.sha256(options.compiler)

    binaries = {}
    for name in CASES:
        receipt["cases"][name], binaries[name] = prepare(name, options, env, scratch)
    check_bend(options, env)
    sample(receipt, binaries)
    summarize(receipt)
    receipt["host"]["load_average_after"] = os.getloadavg()


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name, text in (
            ("compiler", "built semaprax executable"), ("clang", "clang executable"),
            ("scratch", "existing empty directory"), ("bun", "bun executable"),
            ("bend", "clean Bend checkout containing bend2/main.ts")):
        parser.add_argument(f"--{name}", type=Path, required=True, help=text)
    options = parser.parse_args()
    receipt = dict(
        schema="semaprax.native-split.v1", bend_revision=BEND, rounds=ROUNDS, cases={},
        bendrts="--threads N --gpu off",
        scope=dict(
            cold="first start of a fresh executable copy; page cache not cleared",
            warm="later start of an executable that already ran; still a fresh process",
            stack="static compiler frame sizes, not measured stack depth",
            workers="separate untimed instrumented builds",
            claim="local measurement; no speed claim or time threshold"))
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
