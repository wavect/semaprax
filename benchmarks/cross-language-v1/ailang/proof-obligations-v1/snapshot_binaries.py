#!/usr/bin/env python3
"""Compare two built compilers on one-file startup, the 34-pair batch and its replay.

Each lane runs the verifier embedded in its own binary. Results carry no proof
authority. Receipts must repeat byte for byte within a build. Across builds the
tool digests differ, so decisions and replayed failure sites are compared.
"""
import argparse
from collections import Counter
import importlib.util
import json
import os
from pathlib import Path
import statistics
import sys

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("binary_batch", HERE / "batch.py")
batch = importlib.util.module_from_spec(spec)
spec.loader.exec_module(batch)
matrix, compare, session, need = batch.matrix, batch.compare, batch.session, batch.need

LANES = ("control", "candidate")
STAGES = ("startup", "batch", "replay")
METRICS = ("wall_ns", "sampled_tree_peak_kib", "leader_wait4_peak_kib")
EXITS = {"proved": 0, "refuted": 3, "incomplete": 4}
DECISIONS = {"static_proof": 34, "bounded_proof": 2, "refuted_replayed": 16}
SNAPSHOT_LIMIT = 320 << 20  # Larger compilers bypass the snapshot under study.


def site(evidence, fallback):
    """Where a replay failed, without arguments, stacks or trace digests."""
    sources = (evidence.get("failure") or {}, evidence, fallback)
    found = {key: next((s[key] for s in sources if s.get(key) is not None), None)
             for key in ("function", "phase", "index", "clause")}
    return found | {"status": evidence["status"]}


def decisions(analysis):
    """Project every function row, including generic instances, onto its decision."""
    rows = []
    for row in analysis["functions"]:
        obligations = row.get("obligations", [])
        pairs = [((row.get("witness") or {}).get("replay"), {}), (row.get("replay"), row)]
        pairs += [(o.get("replay"), o) for o in obligations if o.get("status") == "refuted"]
        rows.append({
            "id": row["id"], "status": row["status"], "reason": row.get("reason"),
            "obligations": [[o.get(key) for key in ("phase", "index", "status", "reason")]
                            for o in obligations],
            "failure_sites": [site(evidence, fallback) for evidence, fallback in pairs
                              if row["status"] == "refuted" and type(evidence) is dict],
        })
    return rows


def spread(values):
    return {"min": min(values), "median": statistics.median(values), "max": max(values)}


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for flag in (*LANES, "python", "scratch"):
        parser.add_argument("--" + flag, required=True, type=Path)
    parser.add_argument("--repetitions", type=int, default=4)
    parser.add_argument("--timeout-ms", type=int, default=300000)
    args = parser.parse_args()
    if not (2 <= args.repetitions <= 20 and args.repetitions % 2 == 0
            and 1000 <= args.timeout_ms <= 300000):
        parser.error("repetitions must be even, 2..20, and timeout-ms 1000..300000")
    if sys.platform not in ("darwin", "linux"):
        parser.error("measurement requires a wait4 host")
    compilers = {lane: getattr(args, lane) for lane in LANES}
    if not all(p.is_absolute() and p.is_file() for p in (*compilers.values(), args.python)):
        parser.error("control, candidate and python must be absolute files")
    if not args.scratch.is_absolute() or not args.scratch.is_dir() or any(args.scratch.iterdir()):
        parser.error("scratch must be an absolute empty directory")
    root = args.scratch.resolve()
    os.environ["TMPDIR"] = str(root)
    work = root / "work"
    work.mkdir()

    # A volume crossing changes both read cost and APFS cloning for one lane.
    stats = {lane: path.stat() for lane, path in compilers.items()}
    need(stats["control"].st_dev == stats["candidate"].st_dev, "compilers are on different volumes")
    need(all(0 < s.st_size <= SNAPSHOT_LIMIT for s in stats.values()),
         "compiler size bypasses the snapshot")
    pins = {**compilers, "python": args.python, "driver": Path(__file__).resolve(),
            "batch": HERE / "batch.py", "matrix": HERE / "matrix.py",
            "cases": HERE / "matrix_cases.py", "compare": HERE / "compare.py",
            "meter": compare.SESSION}
    hashes = {key: compare.sha(path) for key, path in pins.items()}

    cases = matrix.matrix_cases.build(compare.AILANG, compare.VERIFY.parent, compare.sources())
    need(len(cases) == 34 and sum(len(c.targets) for c in cases) == 52, "matrix inventory changed")
    # The same representative as batch.py's first standalone process.
    need(cases[0].name == "records.true", "startup representative changed")
    paths = []
    for i, case in enumerate(cases):
        paths.append(root / f"{i:02d}-{case.name}.spx")
        paths[-1].write_bytes(case.spx)

    def invoke(lane, operands, status, replay=None):
        command = [compilers[lane], "verify", "--contracts", *operands, "--full",
                   "--solver", args.python, "--scratch", work, "--timeout-ms", args.timeout_ms]
        if replay is not None:
            command += ["--replay", replay]
        run = compare.invoke(list(map(str, command)), args.timeout_ms / 1000 + 5)
        need(run.get("exit") == status and not run["stderr"], lane + " process failed: "
             + str(run.get("reason", (run.get("exit"), run.get("stderr", b"")[-480:]))))
        need(not any(work.iterdir()), lane + " left private files")
        need(run["sampled_tree_peak_kib"] is not None, lane + " has no RSS sample")
        return run

    def inspect(lane, startup, batched):
        """Check one build's receipts once; later samples must repeat these bytes."""
        document = json.loads(batched)
        modules = document["modules"]
        need(document["schema"] == "semaprax.contract-batch.v1" and document["authority"] == "none"
             and document["status"] == "refuted" and len(modules) == len(cases),
             lane + " batch coverage mismatch")
        # Snapshots and isolated contexts must not make batching observable.
        need(json.loads(startup) == modules[0]["receipt"], lane + " startup and batch receipts differ")
        totals, result = Counter(), {}
        tools = modules[0]["receipt"]["tools"]
        for case, path, module in zip(cases, paths, modules, strict=True):
            need(module["path_digest"] == session.digest(os.fsencode(path)), "path digest mismatch")
            report = module["receipt"]
            need(report["tools"] == tools, lane + " tools differ between modules")
            synthetic = {"exit": EXITS[report["status"]], "stdout": json.dumps(report).encode(),
                         "stderr": b""}
            rows = matrix.spx_rows(case, synthetic, case.spx, hashes[lane], root)
            need(not matrix.contradictions(case, rows), lane + " contradiction on " + case.name)
            totals.update(row["category"] for row in rows.values())
            result[case.name] = {
                "graph": report["graph"], "status": report["status"],
                "targets": {name: row["category"] for name, row in rows.items()},
                "functions": decisions(report["analysis"])}
        need(totals == DECISIONS, lane + " unexpected decisions: " + str(dict(totals)))
        analyses = {c.name: m["receipt"]["analysis"] for c, m in zip(cases, modules)}
        return {"tools": tools, "decisions": result, "analyses": analyses}

    # Discard one process per build so executable assessment and first-touch
    # solver reads do not land on whichever lane happens to run first.
    warmup = {lane: compare.public(invoke(lane, [paths[0]], 0)) for lane in LANES}

    receipts, builds, samples = {}, {}, []
    for i in range(args.repetitions):
        order = LANES if i % 2 == 0 else LANES[::-1]
        sample = {"order": order}
        for lane in order:
            startup = invoke(lane, [paths[0]], 0)
            batched = invoke(lane, ["--batch", *paths], 3)
            wires = (startup["stdout"], batched["stdout"])
            receipt = root / (lane + "-batch.json")
            if lane not in receipts:
                builds[lane] = inspect(lane, *wires)
                receipts[lane] = wires
                receipt.write_bytes(batched["stdout"])
            need(receipts[lane] == wires, lane + " receipt changed between samples")
            replayed = invoke(lane, ["--batch", *paths], 3, receipt)
            need(replayed["stdout"] == batched["stdout"] == receipt.read_bytes(),
                 lane + " batch receipt replay differs")
            sample[lane] = {stage: compare.public(run)
                            for stage, run in zip(STAGES, (startup, batched, replayed))}
        samples.append(sample)
        # Keep finished samples for diagnosis if a later one is refused.
        (root / "samples.json").write_text(json.dumps(samples, sort_keys=True))
        if i == 0:
            left, right = (builds[lane]["decisions"] for lane in LANES)
            drift = [name for name in left if left[name] != right[name]]
            need(not drift, "builds disagree on decisions or failure sites: " + str(drift))
    need(all(p.read_bytes() == c.spx for p, c in zip(paths, cases)), "source changed")
    need({key: compare.sha(path) for key, path in pins.items()} == hashes, "tool or driver changed")

    left, right = (dict(builds[lane]["tools"]) for lane in LANES)
    review = [left.pop("review"), right.pop("review")]
    need(left == right, "builds used different Python or solver files")
    changed = sorted(name for name in review[0].keys() | review[1].keys()
                     if review[0].get(name) != review[1].get(name))
    before, after = (builds[lane]["analyses"] for lane in LANES)

    summary = {}
    for stage in STAGES:
        for metric in METRICS:
            a, b = ([s[lane][stage][metric] for s in samples] for lane in LANES)
            differences = [y - x for x, y in zip(a, b)]
            summary.setdefault(stage, {})[metric] = {
                "control": spread(a), "candidate": spread(b),
                "paired_differences": differences,
                "median_paired_difference": statistics.median(differences)}
    print(json.dumps({
        "schema": "semaprax.snapshot-binary-comparison.v1", "authority": "none",
        "platform": sys.platform, "machine": os.uname().machine,
        "cases": len(cases), "targets": 52, "repetitions": args.repetitions,
        "startup_case": cases[0].name, "tools": hashes,
        "compiler_bytes": {lane: s.st_size for lane, s in stats.items()},
        "scratch_shares_compiler_volume": root.stat().st_dev == stats["control"].st_dev,
        "identical_binaries": hashes["control"] == hashes["candidate"],
        "changed_verifier_modules": changed, "solver_inventory": left,
        "sources": [{"case": c.name, "sha256": session.digest(c.spx)} for c in cases],
        "decision_counts": DECISIONS, "decisions": builds["control"]["decisions"],
        # Same decision and site, but another argument, stack, trace or core.
        "evidence_differences": [name for name in before if before[name] != after[name]],
        "warmup": warmup, "summary": summary, "samples": samples,
        "scope": {
            "wall": "whole CLI process, including launcher, snapshot staging and Python startup",
            "rss": "summed process-tree samples count shared pages twice and can miss short peaks",
            "leader": "wait4 value of the CLI leader; not a simultaneous process-tree total",
            "order": "lanes alternate; stages within a lane always run startup, batch, replay",
            "warmup": "one discarded startup per build; filesystem caches are never cleared",
            "not_measured": ["build profile or source revision", "private disk use", "page cache",
                             "short reads", "late changes", "cancellation cleanup"],
        },
    }, sort_keys=True, indent=2))


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, KeyError, TypeError, AttributeError) as error:
        print("measurement refused: " + (str(error) or type(error).__name__), file=sys.stderr)
        sys.exit(2)
