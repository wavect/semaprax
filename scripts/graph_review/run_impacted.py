"""Replay checked-call impact and interpret selected bounded assertions."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import impact  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402

MAX_SELECTED = 16


def require(value, message):
    if not value:
        raise ValueError(message)


def eligible(nodes, root):
    """Admit only persistent, pure, scalar call trees and an assertion root."""
    if root not in nodes:
        return "removed"
    node = nodes[root]
    if node.get("params") != [] or not node.get("ensures_graph"):
        return "unsupported"
    pending, visited = [root], set()
    while pending:
        key = pending.pop()
        if key in visited:
            continue
        visited.add(key)
        n = nodes.get(key)
        if (
            n is None
            or n.get("persistent") is not True
            or n.get("effects") != []
            or n.get("return_type_id") not in regression.SCALARS
            or type(n.get("params")) is not list
            or any(
                p.get("type_id") not in regression.SCALARS
                or p.get("ownership_mode") != "value"
                for p in n["params"]
            )
        ):
            return "unsupported"
        pending.extend(n["calls"])
    return None


def classify(outcome):
    kind = outcome.get("kind")
    if kind == "returned":
        return "returned"
    if kind == "failed":
        return (
            "postcondition_failed"
            if review.encode(outcome) == review.encode(regression.POST)
            else "runtime_failed"
        )
    if kind in ("fuel_exhausted", "call_depth_exceeded"):
        return kind
    raise ValueError("unsupported interpreter outcome")


def run(compiler, before, after, roots, receipt):
    paths = [before, after, roots, receipt]
    limits = [
        review.MAX_SOURCE,
        review.MAX_SOURCE,
        impact.MAX_INVENTORY,
        review.MAX_REPORT,
    ]
    original = [
        review.read(path, limit) for path, limit in zip(paths, limits, strict=True)
    ]
    binary = regression.file_digest(compiler)

    def unchanged():
        require(
            all(
                review.read(p, limit) == data
                for p, limit, data in zip(paths, limits, original, strict=True)
            ),
            "input changed during execution",
        )
        require(
            regression.file_digest(compiler) == binary,
            "compiler changed during execution",
        )

    # Treat caller receipt as opaque: fresh generation supplies every selected ID.
    full = impact.generate(compiler, before, after, roots)
    require(full == original[3], "stale or different full impact receipt")
    doc = json.loads(full)
    require(
        doc["compiler"] == binary
        and doc["before"]["source"] == review.digest(original[0])
        and doc["after"]["source"] == review.digest(original[1])
        and doc["inventory"] == review.digest(original[2]),
        "impact identity drift",
    )
    selected = [row["id"] for row in doc["roots"] if row["selected"]]
    unchanged()
    if len(selected) > MAX_SELECTED:
        report = dict(
            schema="semaprax.impacted-assertions.v1",
            authority="none",
            impact=review.digest(full),
            selected=len(selected),
            status="limit_exceeded",
            cases=[],
        )
        return review.encode(report), 4
    if not selected:
        report = dict(
            schema="semaprax.impacted-assertions.v1",
            authority="none",
            impact=review.digest(full),
            selected=0,
            status="zero_selected",
            cases=[],
        )
        return review.encode(report), 4
    graph_bytes, graph_binary = review.compile_snapshot(compiler, original[1])
    require(
        graph_binary == binary and review.digest(graph_bytes) == doc["after"]["graph"],
        "graph drift",
    )
    _, nodes, _ = impact.checked(graph_bytes, original[1], binary)
    cases = []
    with tempfile.TemporaryDirectory(prefix="spx-impacted-") as tmp:
        work = Path(tmp)
        (work / "probe.spx").write_bytes(original[1])
        for key in selected:
            unchanged()
            unsupported = eligible(nodes, key)
            if unsupported:
                cases.append(dict(id=key, outcome=unsupported))
                continue
            info, node = regression.checked(compiler, original[1], key, binary)
            require(
                info["graph"] == doc["after"]["graph"]
                and info["revision"] == doc["after"]["revision"],
                "graph changed during execution",
            )
            unchanged()
            result = regression.evaluate(compiler, work, original[1], info, node, [])
            unchanged()
            cases.append(
                dict(
                    id=key,
                    outcome=classify(result["outcome"]),
                    interpreter=result["interpreter"],
                    detail=result["outcome"],
                )
            )
    unchanged()
    outcomes = {case["outcome"] for case in cases}
    if outcomes & {"postcondition_failed", "runtime_failed"}:
        status, code = "failed", 3
    elif outcomes != {"returned"}:
        status, code = "inconclusive", 4
    else:
        status, code = "all_returned", 0
    report = dict(
        schema="semaprax.impacted-assertions.v1",
        authority="none",
        impact=review.digest(full),
        selected=len(selected),
        status=status,
        cases=cases,
    )
    wire = review.encode(report)
    require(len(wire) <= review.MAX_REPORT, "assertion report exceeds limit")
    return wire, code


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for key in ("compiler", "before", "after", "roots", "verify"):
        parser.add_argument("--" + key, type=Path, required=True)
    args = parser.parse_args()
    try:
        wire, status = run(
            args.compiler, args.before, args.after, args.roots, args.verify
        )
        sys.stdout.buffer.write(wire)
        return status
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"impacted assertions refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
