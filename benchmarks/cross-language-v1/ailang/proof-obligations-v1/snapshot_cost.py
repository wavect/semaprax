#!/usr/bin/env python3
"""Screen two compiler_reads.py variants on the 34-pair batch without a rebuild.

Loose modules run against one compiler. This decides whether a rebuilt CLI
comparison is worthwhile; it is not evidence about an embedded candidate.
"""
import argparse
from collections import Counter
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import stat
import statistics
import sys
import tempfile
from time import perf_counter_ns as now, thread_time_ns
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
CHANGED = "compiler_reads.py"
LANES = ("control", "candidate")


def need(ok, message):
    if not ok:
        raise ValueError(message)


def probe(work, compiler, expected, *sources):
    """Attribute reads in a separate process, outside every timed sample."""
    need(sys.flags.isolated and sys.dont_write_bytecode, "use Python -I -B")
    modules = {path.name for path in work.glob("*.py")}
    live = compiler.stat()

    def files():
        """Map private files, by name in work or by open descriptor, to sizes."""
        found = {}
        for path in work.rglob("*"):
            if path.name not in modules and path.is_file():
                info = path.stat()
                found[info.st_dev, info.st_ino] = info.st_size
        for name in os.listdir("/dev/fd"):
            try:
                info = os.fstat(int(name))
            except OSError:
                continue  # The directory listing's own descriptor is closed.
            if stat.S_ISREG(info.st_mode) and not os.path.samestat(info, live):
                found[info.st_dev, info.st_ino] = info.st_size
        return found

    peak = sum(files().values())
    staged = work / "compiler.snapshot"
    need(peak == (staged.stat().st_size if staged.exists() else 0), "unexpected open file")
    sys.path.insert(0, str(work))
    tempfile.tempdir = str(work)
    import compiler_batch
    import compiler_reads
    import compiler_verify
    import review

    reads, sizes, background = {"compiler": [], "solver_library": []}, {}, []
    original_digest, original_verify = review._file_digest, compiler_verify._verify

    def digest(path):
        if path == compiler:
            kind = "compiler"
        elif path.parent.name == "lib" and path.name.startswith("libz3."):
            kind = "solver_library"
        else:
            return original_digest(path)
        wall, cpu = now(), thread_time_ns()
        value = original_digest(path)
        reads[kind].append((thread_time_ns() - cpu, now() - wall))
        sizes[kind] = path.stat().st_size
        return value

    def verify(*args, **kwargs):
        nonlocal peak
        result = original_verify(*args, **kwargs)
        # Inventory threads are joined here and batch snapshots are still open.
        peak = max(peak, sum(files().values()))
        return result

    owner = compiler_reads.CompilerReads
    snapshot = getattr(owner, "_snapshot", None)

    def measured_snapshot(self):
        begin = thread_time_ns()
        try:
            return snapshot(self)
        finally:
            background.append(thread_time_ns() - begin)

    with (
        patch.object(review, "_file_digest", digest),
        patch.object(compiler_verify, "_verify", verify),
        patch.object(owner, "_snapshot", measured_snapshot, create=True)
        if snapshot is not None else patch.dict({}),
    ):
        code, wire = compiler_batch.verify_batch(compiler, list(sources), None)
    need(code == 3 and wire == expected.read_bytes(), "probe receipt drift")
    need(not files(), "private file survived the batch")
    need(len(reads["solver_library"]) == 2 * len(sources) + 1
         and len(reads["compiler"]) >= 2 * len(sources) + 1, "live read coverage changed")
    return {
        "private_disk_peak_bytes": peak,
        "background_snapshot_cpu_ns": sum(background) if background else None,
        "reads": {kind: {
            "calls": len(rows), "file_bytes": sizes[kind],
            "first_cpu_ns": rows[0][0], "first_wall_ns": rows[0][1],
            "reread_cpu_ns": sum(row[0] for row in rows[1:]),
            "reread_wall_ns": sum(row[1] for row in rows[1:]),
        } for kind, rows in reads.items()},
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for flag in ("compiler", "python", "scratch", *LANES):
        parser.add_argument("--" + flag, required=True, type=Path)
    parser.add_argument("--repetitions", type=int, default=6)
    parser.add_argument("--timeout-ms", type=int, default=300000)
    args = parser.parse_args()
    if not (2 <= args.repetitions <= 20 and args.repetitions % 2 == 0
            and 1000 <= args.timeout_ms <= 300000):
        parser.error("repetitions must be even, 2..20, and timeout-ms 1000..300000")
    if sys.platform not in ("darwin", "linux"):
        parser.error("measurement requires a wait4 host")
    if not all(p.is_absolute() and p.is_file() for p in (args.compiler, args.python)):
        parser.error("compiler and python must be absolute files")
    if not args.scratch.is_absolute() or not args.scratch.is_dir() or any(args.scratch.iterdir()):
        parser.error("scratch must be an absolute empty directory")
    root = args.scratch.resolve()
    os.environ["TMPDIR"] = str(root)

    spec = importlib.util.spec_from_file_location("snapshot_batch", HERE / "batch.py")
    batch = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(batch)
    matrix, compare, session = batch.matrix, batch.compare, batch.session

    bundle = ROOT / "src/cli/verify/bundle.rs"
    names = re.findall(r'"([a-z0-9_]+\.py)"', bundle.read_text())
    need({CHANGED, "compiler_batch.py"} <= set(names), "unexpected bundle inventory")
    # Hold both variants in memory so later edits cannot change a lane.
    code = {lane: {name: (getattr(args, lane) / name).read_bytes() for name in names}
            for lane in LANES}
    drift = [name for name in names if code["control"][name] != code["candidate"][name]]
    need(set(drift) <= {CHANGED}, "lanes differ outside compiler_reads.py: " + str(drift))

    pins = {"compiler": args.compiler, "python": args.python, "driver": Path(__file__),
            "batch": HERE / "batch.py", "matrix": HERE / "matrix.py",
            "cases": HERE / "matrix_cases.py", "compare": HERE / "compare.py",
            "meter": compare.SESSION, "bundle": bundle}
    hashes = {key: compare.sha(path) for key, path in pins.items()}
    cases = matrix.matrix_cases.build(compare.AILANG, compare.VERIFY.parent, compare.sources())
    need(len(cases) == 34 and sum(len(c.targets) for c in cases) == 52, "matrix inventory changed")
    paths = []
    for i, case in enumerate(cases):
        paths.append(root / f"{i:02d}-{case.name}.spx")
        paths[-1].write_bytes(case.spx)
    timeout = args.timeout_ms / 1000 + 5

    def invoke(command, status):
        run = compare.invoke(list(map(str, command)), timeout)
        need(run.get("exit") == status and not run["stderr"], "process failed: "
             + str(run.get("reason", run.get("stderr", b"")[-480:])))
        return run

    cli_work = root / "cli"
    cli_work.mkdir()
    cli = invoke([args.compiler, "verify", "--contracts", "--batch", *paths, "--full",
                  "--solver", args.python, "--scratch", cli_work,
                  "--timeout-ms", args.timeout_ms], 3)
    need(not any(cli_work.iterdir()), "CLI left private files")
    modules = json.loads(cli["stdout"])["modules"]
    need(len(modules) == len(cases), "batch coverage mismatch")
    totals = Counter()
    for case, path, module in zip(cases, paths, modules):
        need(module["path_digest"] == session.digest(os.fsencode(path)), "path digest mismatch")
        report = module["receipt"]
        run = {"exit": {"proved": 0, "refuted": 3, "incomplete": 4}[report["status"]],
               "stdout": json.dumps(report).encode(), "stderr": b""}
        rows = matrix.spx_rows(case, run, case.spx, hashes["compiler"], root)
        need(not matrix.contradictions(case, rows), "contradiction on " + case.name)
        totals.update(row["category"] for row in rows.values())
    need(totals == {"static_proof": 34, "bounded_proof": 2, "refuted_replayed": 16},
         "unexpected decisions: " + str(totals))

    # Receipts bind the verifier source. The control must match the CLI byte for
    # byte. The candidate may change only its own digest, once per module.
    def entry(lane):
        return f'"{CHANGED}":"{session.digest(code[lane][CHANGED])}"'.encode()

    need(cli["stdout"].count(entry("control")) == len(cases),
         "control compiler_reads.py is not the one embedded in the compiler")
    expected = {}
    for lane in LANES:
        expected[lane] = root / (lane + ".json")
        expected[lane].write_bytes(cli["stdout"].replace(entry("control"), entry(lane)))

    def worker(lane, instrumented):
        work = root / "worker"
        work.mkdir()
        try:
            for name, data in code[lane].items():
                (work / name).write_bytes(data)
            begin = now()
            # The CLI launcher stages this copy on macOS, possibly as an APFS
            # clone. Keep the Python copy outside the worker's wall time.
            if sys.platform == "darwin" and args.compiler.stat().st_size <= 320 << 20:
                shutil.copyfile(args.compiler, work / "compiler.snapshot")
            staging = now() - begin
            python = [args.python, "-I", "-B"]
            if instrumented:
                run = invoke([*python, Path(__file__).resolve(), "--probe", work,
                              args.compiler, expected[lane], *paths], 0)
                result = json.loads(run["stdout"])
            else:
                run = invoke([*python, work / "compiler_batch.py", args.compiler, "", *paths], 3)
                need(run["stdout"] == expected[lane].read_bytes(), lane + " receipt differs from CLI")
                result = compare.public(run) | {"staging_ns": staging}
            need({p.name for p in work.iterdir()} == set(names), lane + " left private files")
            return result
        finally:
            shutil.rmtree(work)

    samples = []
    for i in range(args.repetitions):
        order = LANES if i % 2 == 0 else LANES[::-1]
        row = {"order": order, "timed": {}, "probe": {}}
        for kind in ("timed", "probe"):
            for lane in order:
                row[kind][lane] = worker(lane, kind == "probe")
        calls = [{k: v["calls"] for k, v in row["probe"][lane]["reads"].items()} for lane in LANES]
        need(calls[0] == calls[1], "lanes performed different live reads: " + str(calls))
        samples.append(row)
        (root / "samples.json").write_text(json.dumps(samples, sort_keys=True))
    need(all(p.read_bytes() == c.spx for p, c in zip(paths, cases)), "source changed")
    need({key: compare.sha(path) for key, path in pins.items()} == hashes, "tool or driver changed")

    metrics = {
        "wall_ns": lambda s, lane: s["timed"][lane]["wall_ns"],
        "sampled_tree_peak_kib": lambda s, lane: s["timed"][lane]["sampled_tree_peak_kib"],
        "leader_wait4_peak_kib": lambda s, lane: s["timed"][lane]["leader_wait4_peak_kib"],
        "private_disk_peak_bytes": lambda s, lane: s["probe"][lane]["private_disk_peak_bytes"],
        "compiler_reread_cpu_ns": lambda s, lane: s["probe"][lane]["reads"]["compiler"]["reread_cpu_ns"],
        "library_reread_cpu_ns": lambda s, lane: s["probe"][lane]["reads"]["solver_library"]["reread_cpu_ns"],
    }
    summary = {}
    for name, get in metrics.items():
        pairs = [tuple(get(s, lane) for lane in LANES) for s in samples]
        need(all(None not in pair for pair in pairs), "missing samples for " + name)
        summary[name] = {"median_control": statistics.median(a for a, _ in pairs),
                         "median_candidate": statistics.median(b for _, b in pairs),
                         "paired_differences": [b - a for a, b in pairs],
                         "median_paired_difference": statistics.median(b - a for a, b in pairs)}
    print(json.dumps({
        "schema": "semaprax.snapshot-cost-screen.v1", "authority": "none",
        "platform": sys.platform, "cases": len(cases), "targets": 52,
        "repetitions": args.repetitions, "decision_counts": dict(totals),
        "identical_lanes": not drift, "tools": hashes,
        "variants": {lane: session.digest(code[lane][CHANGED]) for lane in LANES},
        "sources": [{"case": c.name, "sha256": session.digest(c.spx)} for c in cases],
        "cli_control": compare.public(cli), "summary": summary, "samples": samples,
        "scope": {
            "receipts": "control equals the CLI bytes; candidate differs only in its compiler_reads.py digest",
            "wall": "loose worker including imports; launcher and staging copy excluded",
            "rss": "sampled process-tree sum can miss short peaks; wait4 is the leader high-water mark",
            "disk": "apparent bytes of private files open or named after each module; APFS sharing not measured",
            "reads": "thread CPU from separate instrumented processes; phases overlap and are not additive",
            "not_measured": ["embedded candidate", "one-file startup", "receipt replay", "cancellation cleanup"],
        },
    }, sort_keys=True, indent=2))


if __name__ == "__main__":
    try:
        if sys.argv[1:2] == ["--probe"]:
            print(json.dumps(probe(*map(Path, sys.argv[2:])), sort_keys=True))
        else:
            main()
    except (ValueError, OSError, KeyError, TypeError) as error:
        print("measurement refused: " + str(error), file=sys.stderr)
        sys.exit(2)
