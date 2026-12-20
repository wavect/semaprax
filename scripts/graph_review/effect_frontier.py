"""Read-only, bounded proposal for propagating one declared effect to callers."""

import argparse
from collections import deque
from pathlib import Path
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import capability_paths as paths
import regression
import review

TOOL_FILES = (
    "effect_frontier.py",
    "capability_paths.py",
    "impact.py",
    "policy.py",
    "regression.py",
    "review.py",
)
MAX_WORK = 1000000
TOKEN = re.compile(r"[A-Za-z_][A-Za-z0-9_]*(?:\.[A-Za-z_][A-Za-z0-9_]*)+")


def tool_receipt():
    root = Path(__file__).resolve().parent
    return {name: regression.file_digest(root / name) for name in TOOL_FILES}


def project(data, source, binary, target, effect, tools):
    paths.require(type(target) is str and 0 < len(target) <= 1024, "invalid target")
    paths.require(
        type(effect) is str and len(effect) <= 1024 and TOKEN.fullmatch(effect),
        "invalid dotted effect",
    )
    meta, nodes, _ = paths.checked_graph(data, source, binary, allow_plain_place=True)
    paths.require(target in nodes, "unknown target")
    # All callers must be identifiable, including those outside the frontier.
    paths.require(
        all(n["persistent"] is True for n in nodes.values()),
        "function lacks persistent identity",
    )
    raw = paths.decode(data)
    ids = [n.get("id") for n in raw["nodes"] if isinstance(n.get("id"), str)]
    paths.require(len(ids) == len(set(ids)), "ambiguous identity")
    reverse = {name: [] for name in nodes}
    for name, node in nodes.items():
        for callee in review.names(node, "calls"):
            if callee in reverse:
                reverse[callee].append(name)
    for callers in reverse.values():
        callers.sort()
    queue = deque([target])
    witnesses = {target: [target]}
    missing, covered = [], []
    work = 0
    while queue:
        name = queue.popleft()
        witness = witnesses[name]
        row = dict(id=name, path=witness)
        if effect in review.names(nodes[name], "effects"):
            covered.append(row)
            continue
        missing.append(row)
        work += 1 + len(reverse[name])
        paths.require(work <= MAX_WORK, "frontier work exceeds limit")
        for caller in reverse[name]:
            if caller not in witnesses:
                paths.require(
                    len(witness) < review.MAX_DEPTH, "caller path exceeds limit"
                )
                witnesses[caller] = witness + [caller]
                queue.append(caller)
    return dict(
        schema="semaprax.effect-frontier.v1",
        authority="none",
        tools=tools,
        **meta,
        target=target,
        effect=effect,
        missing_module_permit=effect not in meta["permits"],
        needs_effect=sorted(missing, key=lambda x: x["id"]),
        already_covered=sorted(covered, key=lambda x: x["id"]),
        nonclaims=[
            "static_proposal_not_source_edit",
            "no_capability_grant",
            "local_module_only",
            "not_full_program_verification",
            "effect_admissibility_not_proven",
        ],
    )


def generate(
    compiler,
    source_path,
    target,
    effect,
    scratch,
    compact=False,
    max_bytes=review.MAX_REPORT,
    verify=None,
):
    paths.require(
        scratch.is_absolute() and scratch.is_dir(), "absolute scratch required"
    )
    paths.require(0 < max_bytes <= review.MAX_REPORT, "invalid output limit")
    source = review.read(source_path, review.MAX_SOURCE)
    tools = tool_receipt()
    previous = tempfile.tempdir
    try:
        tempfile.tempdir = str(scratch)
        graph, binary = review.compile_snapshot(compiler, source)
        result = project(graph, source, binary, target, effect, tools)
        graph2, binary2 = review.compile_snapshot(compiler, source)
        paths.require(graph == graph2 and binary == binary2, "graph drift")
    finally:
        tempfile.tempdir = previous
    paths.require(
        review.read(source_path, review.MAX_SOURCE) == source
        and regression.file_digest(compiler) == binary
        and tool_receipt() == tools,
        "input drift",
    )
    full = review.encode(result)
    paths.require(len(full) <= review.MAX_REPORT, "report too large")
    paths.require(verify is None or verify == full, "stale receipt")
    wire = full
    if compact:
        wire = review.encode(
            dict(
                schema="semaprax.effect-frontier-compact.v1",
                authority="none",
                full_report=review.digest(full),
                target=target,
                effect=effect,
                missing_module_permit=result["missing_module_permit"],
                needs_effect_count=len(result["needs_effect"]),
                already_covered_count=len(result["already_covered"]),
            )
        )
    paths.require(len(wire) <= max_bytes, "report exceeds output limit")
    return wire


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "source", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--target", required=True)
    parser.add_argument("--effect", required=True)
    parser.add_argument("--verify", type=Path)
    parser.add_argument("--compact", action="store_true")
    parser.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    args = parser.parse_args()
    try:
        previous = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        wire = generate(
            args.compiler,
            args.source,
            args.target,
            args.effect,
            args.scratch,
            args.compact,
            args.max_bytes,
            previous,
        )
        sys.stdout.buffer.write(wire)
        return 0
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"effect frontier refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
