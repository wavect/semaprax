"""Check alternative scalar bodies against a fixed specification and baseline behavior."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import batch
import behavior_preview
import impact
import preview_edit
import regression
import review
from regression import require


def identities():
    return {
        p.name: regression.file_digest(p)
        for p in (Path(__file__).resolve(), Path(behavior_preview.__file__).resolve())
    }


def snapshot(compiler, source, proof, binary, graphs=None):
    if graphs is None:
        raw, tool = review.compile_snapshot(compiler, source, binary)
    else:
        require(source in graphs, "missing retained graph")
        raw, tool = graphs[source]
    info, nodes, other = impact.checked(raw, source, tool)
    require(
        proof["authority"] == "none"
        and proof["compiler"] == tool == binary
        and proof["source"] == review.digest(source)
        and proof["graph"] == review.digest(raw)
        and proof["revision"] == info["revision"]
        and proof["other"] == other
        and [row["id"] for row in proof["rows"]] == sorted(nodes)
        and all(n.get("persistent") is True for n in nodes.values()),
        "proof inventory or graph drift",
    )
    return nodes


def scalar_cleanup(plan):
    # The checked compiler also emits failure edges for arithmetic in the
    # body. Only a plan with no ownership work can travel with that body.
    return (
        isinstance(plan, dict)
        and plan.get("schema") == "semaprax.cleanup-plan.v2"
        and plan.get("slots") == []
        and plan.get("entry_state", {}).get("live_owned_parameters") == []
        and bool(plan.get("exits"))
        and all(edge.get("finalize_in_order") == [] for edge in plan["exits"])
    )


def changes(left, right):
    """Compare fixed declarations separately from checked scalar bodies."""
    specification = []
    bodies = []
    for identity in sorted(left.keys() | right.keys()):
        if identity not in left or identity not in right:
            specification.append(identity)
            continue
        a, b = dict(left[identity]), dict(right[identity])
        old, new = a.pop("body"), b.pop("body")
        if review.encode(old) != review.encode(new):
            bodies.append(identity)
            if scalar_cleanup(a.get("cleanup")) and scalar_cleanup(b.get("cleanup")):
                del a["cleanup"], b["cleanup"]
        if review.encode(a) != review.encode(b):
            specification.append(identity)
    return specification, bodies


def replay(compiler, sources, revisions, nodes, comparison):
    predicted = comparison["predicted"]
    require(len(predicted) == 2 and predicted[0] != predicted[1], "invalid prediction")
    observations = []
    with tempfile.TemporaryDirectory(prefix="behavior-alternative-") as root:
        work = Path(root)
        for source, revision, node, value in zip(
            sources, revisions, nodes, predicted, strict=True
        ):
            (work / "probe.spx").write_bytes(source)
            actual = regression.evaluate(
                compiler,
                work,
                source,
                {"revision": revision},
                node,
                comparison["arguments"],
            )
            outcome = actual["outcome"]
            require(
                outcome["kind"] == "returned" and outcome["value"] == value,
                "behavior did not replay",
            )
            observations.append(actual)
    return observations


def assess(compiler, sources, report, left, right):
    old, new = report["before"], report["after"]
    specification, bodies = changes(left, right)
    metadata = old["other"] != new["other"]
    status = report["status"]
    reason = "none" if status == "clear" else "preview"
    identity = None
    if status != "clear":
        failed = "refuted" if status == "refuted" else "incomplete"
        identity = next((r["id"] for r in new["rows"] if r["status"] == failed), None)
        if identity is None:
            relation = "breaking" if status == "refuted" else "inconclusive"
            identity = next(
                (
                    r["id"]
                    for r in report["contracts"]["rows"]
                    if r["status"] == relation
                ),
                None,
            )
    comparisons = {}
    if specification or metadata:
        if status != "refuted":
            status = "review"
            reason = "specification" if specification else "module_metadata"
            identity = next(iter(specification), None)
        elif identity is None:
            identity = next(iter(specification), None)
    else:
        results = {r["id"]: r["status"] for r in new["rows"]}
        revisions = (old["revision"], new["revision"])
        for key in bodies:
            nodes = (left[key], right[key])
            comparison = (
                behavior_preview.symbolic(*nodes)
                if results[key] == "proved"
                else dict(status="unproved")
            )
            if comparison["status"] == "difference":
                comparison["observations"] = replay(
                    compiler, sources, revisions, nodes, comparison
                )
                if status != "refuted":
                    status, reason, identity = "refuted", "difference", key
            elif comparison["status"] != "no_difference_found" and status == "clear":
                status, reason, identity = "review", "unknown", key
            comparisons[key] = comparison
    return dict(
        status=status,
        reason=reason,
        id=identity,
        specification=specification,
        metadata_changed=metadata,
        comparisons=comparisons,
    )


def generate(
    compiler, before, paths, scratch, prior, *, reuse_graphs=False, graph_batch=False
):
    require(
        type(reuse_graphs) is bool and type(graph_batch) is bool,
        "invalid graph options",
    )
    baseline, data = batch.inputs(before, paths)
    tools = identities()
    binary = regression.file_digest(compiler)
    # Pass only the inner receipt to the existing independent cold route.
    # No proof or decision is imported from user-supplied evidence.
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        check = None
        if prior is not None:
            check = Path(root) / "expected.json"
            check.write_bytes(review.encode(json.loads(prior)["batch"]))
        (_, wire), graphs = batch._run(
            compiler,
            before,
            paths,
            scratch,
            verify=check,
            graph_batch=graph_batch,
            retain=reuse_graphs and prior is None,
        )
    doc = json.loads(wire)
    require(
        doc["schema"] == "semaprax.batch-preview.v1"
        and doc["authority"] == "none"
        and doc["compiler"] == binary
        and doc["baseline"] == review.digest(baseline)
        and len(doc["rows"]) == len(data)
        and doc["reports"],
        "batch binding",
    )
    first = doc["reports"][0]
    old = first["before"]
    require(
        old["status"] == "proved" and all(r["status"] == "proved" for r in old["rows"]),
        "unproved baseline",
    )
    left = snapshot(compiler, baseline, old, binary, graphs)
    assessments, decisions, reasons, reason_kinds = [], [], [], []
    seen = []
    remaining = review.MAX_REPORT - len(wire)
    for i, (row, source) in enumerate(zip(doc["rows"], data, strict=True)):
        version, digest, code, index = row
        require(
            type(index) is int
            and 0 <= index <= len(seen)
            and version == i
            and digest == review.digest(source),
            "candidate identity",
        )
        report = doc["reports"][index]
        require(
            report["before"] == old
            and report["tools"] == first["tools"]
            and report["after"]["source"] == digest
            and preview_edit.EXIT[report["status"]] == code,
            "candidate preview drift",
        )
        if index == len(seen):
            right = snapshot(compiler, source, report["after"], binary, graphs)
            assessment = assess(compiler, (baseline, source), report, left, right)
            remaining -= len(review.encode(assessment))
            require(remaining >= 0, "assessment limit")
            assessments.append(assessment)
            seen.append(source)
            del right
        require(seen[index] == source, "duplicate source drift")
        decisions.append(preview_edit.EXIT[assessments[index]["status"]])
        reasons.append(assessments[index]["id"])
        reason_kinds.append(assessments[index]["reason"])
    require(
        len(seen) == len(doc["reports"])
        and batch.inputs(before, paths) == (baseline, data)
        and regression.file_digest(compiler) == binary
        and identities() == tools
        and batch.identities() == doc["tools"]
        and preview_edit.tools("body") == first["tools"],
        "inputs or tools changed",
    )
    return dict(
        schema="semaprax.behavior-batch.v1",
        authority="none",
        tools=tools,
        batch=doc,
        assessments=assessments,
        decisions=decisions,
        reasons=reasons,
        reason_kinds=reason_kinds,
    )


def render(doc, compact=False, budget=review.MAX_REPORT, prior=None):
    raw = review.encode(doc)
    require(
        len(raw) <= review.MAX_REPORT and (prior is None or raw == prior),
        "stale or oversized behavior receipt",
    )
    decisions = doc["decisions"]
    wire = (
        review.encode(
            dict(
                schema="semaprax.behavior-decisions.v1",
                authority="none",
                full=review.digest(raw),
                decisions=decisions,
                reasons=doc["reasons"],
                reason_kinds=doc["reason_kinds"],
            )
        )
        if compact
        else raw
    )
    require(
        type(budget) is int and len(wire) <= budget <= review.MAX_REPORT, "output limit"
    )
    return (3 if 3 in decisions else 4 if 4 in decisions else 0), wire


def run(
    compiler,
    before,
    paths,
    scratch,
    verify=None,
    compact=False,
    budget=review.MAX_REPORT,
    *,
    reuse_graphs=False,
    graph_batch=False,
):
    require(
        scratch.is_absolute() and scratch.is_dir(), "private absolute scratch required"
    )
    require(
        type(budget) is int and 0 < budget <= review.MAX_REPORT, "invalid byte budget"
    )
    saved = tempfile.tempdir
    try:
        tempfile.tempdir = str(scratch)
        prior = review.read(verify, review.MAX_REPORT) if verify is not None else None
        doc = generate(
            compiler,
            before,
            paths,
            scratch,
            prior,
            reuse_graphs=reuse_graphs,
            graph_batch=graph_batch,
        )
        result = render(doc, compact, budget, prior)
        require(
            verify is None or review.read(verify, review.MAX_REPORT) == prior,
            "receipt drift",
        )
        return result
    finally:
        tempfile.tempdir = saved


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "before", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    parser.add_argument("--after", type=Path, action="append", required=True)
    parser.add_argument("--compact", action="store_true")
    parser.add_argument("--reuse-graphs", action="store_true")
    parser.add_argument("--graph-batch", action="store_true")
    parser.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    args = parser.parse_args()
    try:
        code, wire = run(
            args.compiler,
            args.before,
            args.after,
            args.scratch,
            args.verify,
            args.compact,
            args.max_bytes,
            reuse_graphs=args.reuse_graphs,
            graph_batch=args.graph_batch,
        )
        sys.stdout.buffer.write(wire)
        return code
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        IndexError,
        AttributeError,
        ArithmeticError,
        ImportError,
        RecursionError,
        subprocess.SubprocessError,
    ) as error:
        print(f"Behavior batch refused. {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
