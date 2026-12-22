"""Check a complete pure module using bounded Z3 call expansion or induction."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import call_inventory
import induction_replay
import prove_body
import prove_calls
import prove_induction
import regression
import review
import variant_terms
from regression import require


def tool_ids(*, variant_induction=False):
    tools = prove_induction.tool_ids()
    import variant_calls
    import call_eval

    if variant_induction:
        import induct_variants

        path = Path(induct_variants.__file__).resolve()
        tools["review"][path.name] = regression.file_digest(path)
    for module in (variant_terms, variant_calls, call_eval, sys.modules[__name__]):
        path = Path(module.__file__).resolve()
        tools["review"][path.name] = regression.file_digest(path)
    return tools


def recursive(nodes):
    # Removing leaves also removes diamonds. Only cycles and their callers
    # survive. Do not retry on a different engine after an unknown result.
    edges = {
        key: set(
            prove_calls.dependencies(
                [n["requires_graph"], n["body"], n["ensures_graph"]]
            )
        )
        for key, n in nodes.items()
    }
    while edges:
        leaves = {k for k, v in edges.items() if not v}
        if not leaves:
            return True
        edges = {k: v - leaves for k, v in edges.items() if k not in leaves}
    return False


def generate(compiler, source, *, variant_induction=False):
    tools = tool_ids(variant_induction=variant_induction)
    import induction
    import body_proof
    import variant_calls

    data = review.read(source, review.MAX_SOURCE)
    raw, binary = review.compile_snapshot(compiler, data)
    graph = review.decode(raw)
    variants = any(
        n.get("kind") == "variant" and n.get("identity_origin") != "compiler_owned"
        for n in graph["nodes"]
    )
    profile = variant_calls.profile(graph) if variants else None
    nodes, templates = call_inventory.inventory(
        graph, variants=variants, variant_calls=profile is not None
    )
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
    limits = dict(timeout_ms=body_proof.TIMEOUT_MS, rlimit=body_proof.RESOURCE_LIMIT)
    cycles = recursive(nodes)
    if variant_induction:
        import induct_variants

        require(
            cycles and profile is not None and not templates,
            "recursive Copy variant module required",
        )
        engine = "variant_induction"
        limits.update(
            replay_frames_per_function=variant_calls.MAX_ACTIVE, symbolic_slots=64
        )
        rows = induct_variants.solve(compiler, data, info, nodes, profile)
    elif cycles and profile is None:
        require(
            not templates
            and graph["schema"]
            in ("semaprax.graph.v10", "semaprax.graph.v15", "semaprax.graph.v16"),
            "ordinary recursive module required",
        )

        def replay(root, args):
            return induction_replay.replay(
                compiler, data, info, nodes, root, args, variants=variants
            )

        engine = "induction"
        limits.update(
            frames=induction_replay.MAX_DEPTH,
            events=induction_replay.MAX_EVENTS,
            steps=induction_replay.MAX_STEPS,
        )
        rows = induction.solve(nodes, replay)
    else:
        engine = "variant_calls" if profile is not None else "calls"
        if cycles:
            profile.admit_recursion(nodes)
            engine = "variant_recursion"
            limits.update(frames_per_function=profile.max_active)
        rows = prove_calls.solve_calls(
            compiler, data, info, nodes, variants=variants, profile=profile
        )
    groups, status = prove_calls.summarize(rows, templates)
    require(
        tool_ids(variant_induction=variant_induction) == tools
        and regression.file_digest(compiler) == binary,
        "tool drift",
    )
    require(review.read(source, review.MAX_SOURCE) == data, "source drift")
    return dict(
        schema="semaprax.graph-contract-check.v1",
        authority="none",
        engine=engine,
        variants=variants,
        status=status,
        functions=rows,
        templates=groups,
        input=info,
        tools=tools,
        runtime_limits_proved=False,
        limits=limits,
    )


def render(result, compact, budget, prior=None):
    raw = review.encode(result)
    require(len(raw) <= review.MAX_REPORT, "full report too large")
    require(prior is None or prior == raw, "stale receipt")
    if compact:
        pack = (
            prove_induction.packed
            if result["engine"] in ("induction", "variant_induction")
            else prove_calls.packed
        )
        brief = pack(result, review.digest(raw))
        brief.update(
            schema="semaprax.compact-graph-contract-check.v1",
            engine=result["engine"],
            variants=result["variants"],
            authority="none",
            runtime_limits_proved=False,
        )
        raw = review.encode(brief)
    require(len(raw) <= budget <= review.MAX_REPORT, "response limit")
    return raw


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "source", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    parser.add_argument("--compact", action="store_true")
    parser.add_argument(
        "--variant-induction",
        action="store_true",
        help="prove Copy variant recursion with guarded summaries and payload descent",
    )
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
        result = generate(
            args.compiler, args.source, variant_induction=args.variant_induction
        )
        wire = render(result, args.compact, args.max_bytes, prior)
        require(
            not args.verify or review.read(args.verify, review.MAX_REPORT) == prior,
            "receipt drift",
        )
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
    ) as err:
        print(f"Contract verification refused. {err}", file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
