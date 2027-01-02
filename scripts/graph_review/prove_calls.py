"""Audit local scalar calls and concrete instances in one checked module."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

if "bundle_loader" not in sys.modules:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
import call_inventory
import call_replay
import prove_body
import regression
import review
from regression import require


def tool_ids():
    tools = prove_body.tool_ids()
    import call_proof
    import call_terms
    import call_eval
    import scalar_matches
    import variant_terms

    for module in (
        call_proof,
        call_terms,
        call_replay,
        call_inventory,
        call_eval,
        scalar_matches,
        variant_terms,
        sys.modules[__name__],
    ):
        path = Path(module.__file__).resolve()
        tools["review"][path.name] = regression.file_digest(path)
    return tools


def call_expressions(value):
    if isinstance(value, dict):
        if value.get("kind") == "call":
            yield value
        for child in value.values():
            yield from call_expressions(child)
    elif isinstance(value, list):
        for child in value:
            yield from call_expressions(child)


def dependencies(value):
    for call in call_expressions(value):
        yield call["callee"]


def uses_bitwise(nodes):
    from call_eval import BITWISE

    return any(
        name in BITWISE
        for node in nodes.values()
        for name in dependencies(
            [node["requires_graph"], node["body"], node["ensures_graph"]]
        )
    )


def worst(states):
    values = set(states)
    if "refuted" in values:
        return "refuted"
    return "proved" if values == {"proved"} else "incomplete"


def summarize(rows, templates):
    states = {row["id"]: row["status"] for row in rows}
    groups = [
        dict(id=name, instances=members, status=worst(states[i] for i in members))
        for name, members in sorted(templates.items())
    ]
    return groups, worst([*states.values(), *(g["status"] for g in groups)])


def generate(compiler, source):
    tools = tool_ids()
    import body_proof

    data = review.read(source, review.MAX_SOURCE)
    raw, binary = review.compile_snapshot(compiler, data)
    graph = review.decode(raw)
    words = graph.get("schema") in (
        "semaprax.graph.v10",
        "semaprax.graph.v15",
        "semaprax.graph.v16",
    )
    nodes, templates = call_inventory.inventory(
        graph,
        scalar_matches=graph.get("schema") == "semaprax.graph.v16",
        allow_bitwise=words,
    )
    bitwise = words and uses_bitwise(nodes)
    require(
        nodes and len(nodes) + len(templates) <= prove_body.MAX_FUNCTIONS,
        "invalid callable count",
    )
    require(
        sum(
            2 + len(n["requires_graph"]) + len(n["ensures_graph"])
            for n in nodes.values()
        )
        <= prove_body.MAX_OBLIGATIONS,
        "too many obligations",
    )
    info = dict(
        schema=graph["schema"],
        compiler=binary,
        revision=graph["revision"],
        graph=review.digest(raw),
        source=review.digest(data),
    )
    rows = solve_calls(compiler, data, info, nodes, allow_bitwise=bitwise)
    groups, status = summarize(rows, templates)
    require(
        regression.file_digest(compiler) == binary and tool_ids() == tools, "tool drift"
    )
    require(review.read(source, review.MAX_SOURCE) == data, "source drift")
    return dict(
        schema="semaprax.call-proof.v1",
        profile=(
            "pure-fixed-width-bitwise-concrete.v1"
            if bitwise
            else "pure-fixed-width-concrete.v1"
        )
        if any(
            p.get("type_id") in ("i32", "u8", "usize")
            for node in nodes.values()
            for p in [*node.get("params", []), node.get("result", {})]
        )
        else (
            "pure-bool-i64-bitwise-concrete.v1"
            if bitwise
            else "pure-bool-i64-concrete.v1"
        ),
        authority="none",
        status=status,
        functions=rows,
        templates=groups,
        input=info,
        tools=tools,
        solver_limits=dict(
            timeout_ms=body_proof.TIMEOUT_MS, rlimit=body_proof.RESOURCE_LIMIT
        ),
    )


def solve_calls(
    compiler,
    data,
    info,
    nodes,
    *,
    variants=False,
    profile=None,
    allow_bitwise=False,
    folds=None,
):
    import call_eval
    import call_proof

    if folds:
        import fold_contracts
        import fold_replay

        require(not variants and profile is None, "invalid fold profile")
    rows = []
    remaining = review.MAX_REPORT
    for key, node in sorted(nodes.items()):
        if folds:
            row = call_proof.prove(
                nodes,
                key,
                lower=lambda ns, root: fold_contracts.lower(
                    ns, root, folds, allow_bitwise=allow_bitwise
                ),
            )
            if key in folds:
                row["affine_fold"] = folds[key]
        elif allow_bitwise and profile is None:
            import call_terms

            row = call_proof.prove(
                nodes,
                key,
                lower=lambda ns, root: call_terms.lower(ns, root, allow_bitwise=True),
                reuse_domain=True,
                retry_ensures=True,
                evaluate_inputs="template" not in node,
            )
        elif profile is None:
            ordinary = not variants and "template" not in node
            row = call_proof.prove(
                nodes, key, reuse_domain=ordinary, evaluate_inputs=ordinary
            )
        else:
            require(
                profile.allow_bitwise == allow_bitwise, "invalid variant word profile"
            )
            row = call_proof.prove(nodes, key, lower=profile.lower)
            for item in row["obligations"]:
                if item["args"] is not None:
                    item["args"] = profile.witness(node, item["args"])
        row["dependencies"] = sorted(
            set(
                dependencies(
                    [node["requires_graph"], node["body"], node["ensures_graph"]]
                )
            )
            - (call_eval.BITWISE if allow_bitwise else set())
            - set(__import__("body_terms").INTEGER_CASTS)
        )
        if "template" in node:
            row.update(
                template=node["template"],
                instance=node["instance"],
                type_arguments=[
                    call_inventory.scalar(t) for t in node["type_arguments"]
                ],
            )
        for item in row["obligations"]:
            if item["status"] == "refuted":
                try:
                    item["replay"] = call_replay.replay(
                        compiler,
                        data,
                        info,
                        nodes,
                        key,
                        item,
                        variants=variants,
                        profile=profile,
                        allow_bitwise=allow_bitwise,
                        folds=folds,
                    )
                except call_eval.RecursionLimit:
                    # The solver found a reachable expansion boundary. No
                    # concrete failure was observed before that boundary.
                    item.update(status="incomplete", reason="recursion limit")
                    row["status"] = "incomplete"
                except ValueError as error:
                    if not folds or not isinstance(error, fold_replay.ReplayLimit):
                        raise
                    item.update(
                        status="incomplete", reason="fold replay limit", args=None
                    )
                    row["status"] = "incomplete"
        remaining -= len(review.encode(row))
        require(remaining >= 0, "report too large")
        rows.append(row)
    return rows


def packed(result, digest):
    ids = {row["id"]: i for i, row in enumerate(result["functions"])}

    def pack(ob):
        record = [ob[k] for k in ("phase", "index", "status", "reason", "args")]
        if "core" in ob:
            record.append(ob["core"])
        if "replay" in ob:
            evidence = ob["replay"]
            site = evidence["failure"]
            record.append(
                [
                    evidence["mode"],
                    [ids[f] for f in site["stack"]],
                    site["phase"],
                    site["index"],
                    evidence["clause"],
                    evidence["status"]["domain_id"],
                    evidence["status"]["code"],
                    site["sites"],
                ]
            )
        return record

    return dict(
        schema="semaprax.compact-call-proof.v1",
        full=digest,
        status=result["status"],
        functions=[
            [
                r["id"],
                r["status"],
                [ids[d] for d in r["dependencies"]],
                [pack(ob) for ob in r["obligations"]],
                r.get("reason"),
            ]
            for r in result["functions"]
        ],
        templates=[
            [t["id"], t["status"], [ids[i] for i in t["instances"]]]
            for t in result["templates"]
        ],
    )


def render(result, compact, budget, prior=None):
    raw = review.encode(result)
    require(len(raw) <= review.MAX_REPORT, "full report too large")
    require(prior is None or prior == raw, "stale receipt")
    wire = review.encode(packed(result, review.digest(raw))) if compact else raw
    require(len(wire) <= budget <= review.MAX_REPORT, "response limit")
    return wire


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "source", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    parser.add_argument("--compact", action="store_true")
    parser.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    args = parser.parse_args()
    saved = tempfile.tempdir
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "private absolute scratch required",
        )
        require(0 < args.max_bytes <= review.MAX_REPORT, "invalid byte budget")
        tempfile.tempdir = str(args.scratch)
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        result = generate(args.compiler, args.source)
        wire = render(result, args.compact, args.max_bytes, prior)
        sys.stdout.buffer.write(wire)
        return prove_body.EXIT[result["status"]]
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        ArithmeticError,
        ImportError,
        RecursionError,
        subprocess.SubprocessError,
    ) as exc:
        print(f"Call verification refused. {exc}", file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
