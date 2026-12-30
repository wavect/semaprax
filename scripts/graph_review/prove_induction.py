"""Check local scalar recursion by simultaneous well-founded induction."""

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
import regression
import review
from regression import require


def tool_ids():
    tools = prove_calls.tool_ids()
    import induction
    import induction_terms
    import call_eval

    for module in (
        induction,
        induction_terms,
        induction_replay,
        call_eval,
        sys.modules[__name__],
    ):
        path = Path(module.__file__).resolve()
        tools["review"][path.name] = regression.file_digest(path)
    return tools


def uses_bitwise(nodes):
    from call_eval import BITWISE

    return any(
        name in BITWISE
        for node in nodes.values()
        for name in prove_calls.dependencies(
            [node["requires_graph"], node["body"], node["ensures_graph"]]
        )
    )


def generate(compiler, source):
    tools = tool_ids()
    import induction
    import body_proof

    data = review.read(source, review.MAX_SOURCE)
    raw, binary = review.compile_snapshot(compiler, data)
    graph = review.decode(raw)
    nodes, templates = call_inventory.inventory(graph, allow_bitwise=True)
    require(
        not templates
        and graph["schema"] in ("semaprax.graph.v10", "semaprax.graph.v15"),
        "ordinary scalar module required",
    )
    bitwise = uses_bitwise(nodes)
    info = dict(
        schema=graph["schema"],
        revision=graph["revision"],
        compiler=binary,
        source=review.digest(data),
        graph=review.digest(raw),
    )

    def replay(root, args):
        return induction_replay.replay(
            compiler, data, info, nodes, root, args, allow_bitwise=bitwise
        )

    rows = induction.solve(nodes, replay, allow_bitwise=bitwise)
    require(
        tool_ids() == tools and regression.file_digest(compiler) == binary,
        "tool drift",
    )
    require(review.read(source, review.MAX_SOURCE) == data, "source drift")
    return dict(
        schema="semaprax.induction.v1",
        authority="none",
        profile="checked-scalar-bitwise-lexicographic.v1"
        if bitwise
        else "checked-scalar-lexicographic.v1",
        runtime_limits_proved=False,
        status=prove_calls.worst(r["status"] for r in rows),
        input=info,
        tools=tools,
        functions=rows,
        limits=dict(
            timeout_ms=body_proof.TIMEOUT_MS,
            rlimit=body_proof.RESOURCE_LIMIT,
            frames=induction_replay.MAX_DEPTH,
            events=induction_replay.MAX_EVENTS,
            steps=induction_replay.MAX_STEPS,
        ),
    )


def packed(result, digest):
    rows = result["functions"]
    ids = {r["id"]: i for i, r in enumerate(rows)}

    def refs(items):
        return [ids[key] for key in items]

    def observation(r):
        if "replay" not in r:
            return None
        e = r["replay"]
        site = e["failure"]
        return [
            e["mode"],
            e["args"],
            refs(site["stack"]),
            site["sites"],
            site["phase"],
            site["index"],
            e["clause"],
            e["status"]["domain_id"],
            e["status"]["code"],
        ]

    def slot(ob):
        record = [ob[k] for k in ("phase", "index", "status", "reason", "args")]
        if "target" in ob:
            record.extend([ids[ob["target"]], ob["clause"]])
        if "core" in ob:
            record.append(ob["core"])
        return record

    return dict(
        schema="semaprax.compact-induction.v1",
        full=digest,
        status=result["status"],
        runtime_limits_proved=False,
        functions=[
            [
                r["id"],
                r["status"],
                r["rank"],
                refs(r["component"]),
                r.get("reason"),
                refs(r.get("blockers", [])),
                [slot(o) for o in r["obligations"]],
                observation(r),
            ]
            for r in rows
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
        print(f"Induction verification refused. {exc}", file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
