#!/usr/bin/env python3
"""Compare standalone and batched SEMAPRAX proofs on the 34-pair matrix."""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import statistics
from collections import Counter
import sys

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("batch_matrix", HERE / "matrix.py")
matrix = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = matrix
spec.loader.exec_module(matrix)
compare, session = matrix.compare, matrix.session


def need(ok, message):
    if not ok:
        raise ValueError(message)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for flag in ("compiler", "python", "scratch"):
        parser.add_argument("--" + flag, required=True, type=Path)
    parser.add_argument("--repetitions", type=int, default=3)
    parser.add_argument("--timeout-ms", type=int, default=300000)
    parser.add_argument("--require-identical", action="store_true",
                        help="fail if any standalone witness or full receipt differs from the batch")
    args = parser.parse_args()
    if not (1 <= args.repetitions <= 20 and 1000 <= args.timeout_ms <= 300000):
        parser.error("repetitions must be 1..20 and timeout-ms 1000..300000")
    if sys.platform not in ("darwin", "linux"):
        parser.error("measurement requires a wait4 host")
    if not all(p.is_absolute() and p.is_file() for p in (args.compiler, args.python)):
        parser.error("compiler and python must be absolute files")
    if not args.scratch.is_absolute() or not args.scratch.is_dir() or any(args.scratch.iterdir()):
        parser.error("scratch must be an absolute empty directory")
    root = args.scratch.resolve()
    os.environ["TMPDIR"] = str(root)
    work = root / "work"
    work.mkdir()
    cases = matrix.matrix_cases.build(compare.AILANG, compare.VERIFY.parent, compare.sources())
    need(len(cases) == 34 and sum(len(c.targets) for c in cases) == 52,
         "matrix inventory changed")
    paths = []
    for i, case in enumerate(cases):
        path = root / (f"{i:02d}-" + case.name + ".spx")
        path.write_bytes(case.spx)
        paths.append(path)
    pins = {"compiler": args.compiler, "python": args.python, "driver": Path(__file__),
            "matrix": HERE / "matrix.py", "cases": HERE / "matrix_cases.py",
            "compare": HERE / "compare.py", "meter": compare.SESSION,
            "profile": HERE / "batch_profile.py"}
    hashes = {k: compare.sha(v) for k, v in pins.items()}
    receipt_path = root / "batch.json"
    timeout = args.timeout_ms / 1000
    common = ["--full", "--solver", str(args.python), "--scratch", str(work),
              "--timeout-ms", str(args.timeout_ms)]

    def invoke(operands, replay=None):
        command = [str(args.compiler), "verify", "--contracts", *map(str, operands), *common]
        if replay is not None:
            command += ["--replay", str(replay)]
        run = compare.invoke(command, timeout + 5)
        need("exit" in run and run["exit"] in (0, 3, 4) and not run["stderr"],
             "verification failed or timed out: " + str(run.get("reason", run.get("stderr", b"")[:256])))
        need(len(run["stdout"]) <= session.LIMIT, "receipt exceeds limit")
        return run

    def singles():
        runs, results = [], []
        for path, case in zip(paths, cases):
            run = invoke([path])
            result = matrix.spx_rows(case, run, case.spx, hashes["compiler"], root)
            need(all(v["category"] != "refuted_unreplayed" for v in result.values()),
                 "standalone refutation lacks replay")
            runs.append(run)
            results.append(result)
        return runs, results

    def batch():
        run = invoke(["--batch", *paths])
        document = json.loads(run["stdout"])
        need(document.get("schema") == "semaprax.contract-batch.v1", "wrong batch schema")
        modules = document.get("modules")
        need(type(modules) is list and len(modules) == len(cases), "batch coverage mismatch")
        results, statuses, paths_seen = [], [], set()
        for module, case, path in zip(modules, cases, paths):
            need(type(module) is dict and set(module) == {"path_digest", "receipt"}, "invalid batch module")
            pin, report = module["path_digest"], module["receipt"]
            need(type(pin) is str and len(pin) == 71 and pin.startswith("sha256:")
                 and all(c in "0123456789abcdef" for c in pin[7:]) and pin not in paths_seen
                 and pin == session.digest(os.fsencode(path)),
                 "invalid or duplicate path digest")
            paths_seen.add(pin)
            status = report["status"]
            need(status in ("proved", "refuted", "incomplete"), "unknown module status")
            statuses.append(status)
            synthetic = {"exit": {"proved": 0, "refuted": 3, "incomplete": 4}[status],
                         "stdout": json.dumps(report).encode(), "stderr": b""}
            rows = matrix.spx_rows(case, synthetic, case.spx, hashes["compiler"], root)
            need(all(v["category"] != "refuted_unreplayed" for v in rows.values()),
                 "batch refutation lacks replay")
            results.append(rows)
        expected = 3 if "refuted" in statuses else 4 if "incomplete" in statuses else 0
        need(run["exit"] == expected, "batch status disagrees with modules")
        return run, results, modules

    samples = []
    for i in range(args.repetitions):
        order = ["standalone", "batch"] if i % 2 == 0 else ["batch", "standalone"]
        results = {}
        for lane in order:
            results[lane] = singles() if lane == "standalone" else batch()
        runs, standalone = results["standalone"]
        batched, combined, modules = results["batch"]
        for case, left, right in zip(cases, standalone, combined):
            need(not matrix.contradictions(case, right), "contradiction on " + case.name)
            need({k: v["category"] for k, v in left.items()} ==
                 {k: v["category"] for k, v in right.items()}, "batch differs on " + case.name)
        totals = Counter(v["category"] for row in combined for v in row.values())
        need(totals == {"static_proof": 34, "bounded_proof": 2, "refuted_replayed": 16},
             "unexpected decisions: " + str(totals))
        witness_differences = [case.name for case, left, right in zip(cases, standalone, combined)
                               if left != right]
        receipt_differences = [case.name for case, run, module in zip(cases, runs, modules)
                               if json.loads(run["stdout"]) != module["receipt"]]
        if args.require_identical:
            need(not witness_differences and not receipt_differences,
                 "standalone and batch drift: " + str((witness_differences, receipt_differences)))
        if i:
            need(receipt_path.read_bytes() == batched["stdout"], "repeated batch changed")
        receipt_path.write_bytes(batched["stdout"])
        replayed = invoke(["--batch", *paths], receipt_path)
        need(replayed["exit"] == batched["exit"] and replayed["stdout"] == batched["stdout"],
             "batch receipt replay differs")
        need(all(p.read_bytes() == c.spx for p, c in zip(paths, cases)), "source changed")
        samples.append({"order": order, "witness_differences": witness_differences,
                        "receipt_differences": receipt_differences,
                        "classifications": {case.name: row for case, row in zip(cases, combined)},
                        "standalone_first_process_ns": runs[0]["wall_ns"],
                        "standalone_per_case_ns": {c.name: r["wall_ns"] for c, r in zip(cases, runs)},
                        "standalone_leader_peak_kib": max(r["leader_wait4_peak_kib"] for r in runs),
                        "standalone_wall_ns": sum(r["wall_ns"] for r in runs),
                        "standalone_peak_tree_kib": max((r["sampled_tree_peak_kib"] for r in runs if r["sampled_tree_peak_kib"] is not None), default=None),
                        "batch": compare.public(batched), "replay": compare.public(replayed)})
    # Keep raw samples in the caller's private scratch for diagnosis if
    # the independent instrumentation pass fails to match the receipt.
    (root / "samples.json").write_text(json.dumps(samples, sort_keys=True))
    # Run instrumentation in its own interpreter, outside all wall-time samples.
    probe = compare.invoke([str(args.python), "-I", "-B", str(pins["profile"]),
                            str(args.compiler), str(receipt_path), *map(str, paths)], timeout + 5)
    need(probe.get("exit") == 0 and not probe["stderr"],
         "worker profile failed: " + str(probe.get("stderr", b"")[-480:]))
    phases = json.loads(probe["stdout"])
    need(phases["receipt"] == session.digest(receipt_path.read_bytes()), "profile drift")
    need({k: compare.sha(v) for k, v in pins.items()} == hashes, "tool or driver changed")
    print(json.dumps({"schema": "semaprax.contract-batch-matrix-measurement.v1", "authority": "none",
                      "decision_counts": dict(totals), "phase_probe": phases,
                      "tools": hashes, "sources": [{"case": c.name, "sha256": session.digest(c.spx)} for c in cases],
                      "cases": len(cases), "targets": 52, "repetitions": args.repetitions,
                      "median_standalone_tree_peak_kib": statistics.median(s["standalone_peak_tree_kib"] for s in samples),
                      "median_batch_tree_peak_kib": statistics.median(s["batch"]["sampled_tree_peak_kib"] for s in samples),
                      "first_observation": "first scheduled process; filesystem caches are not cleared",
                      "median_standalone_wall_ns": statistics.median(s["standalone_wall_ns"] for s in samples),
                      "median_batch_wall_ns": statistics.median(s["batch"]["wall_ns"] for s in samples),
                      "median_replay_wall_ns": statistics.median(s["replay"]["wall_ns"] for s in samples),
                      "samples": samples}, sort_keys=True, indent=2))


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, KeyError, TypeError) as error:
        print("measurement refused: " + str(error), file=sys.stderr)
        sys.exit(2)
