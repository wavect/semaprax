"""Recount checked module observations independently on bounded sample programs."""

import argparse
from collections import Counter
from pathlib import Path
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import measure as m

sys.path.insert(0, str(m.ROOT / "scripts/graph_review"))
import module_shape as shape
import review

HERE = Path(__file__).resolve().parent

CASES = (
    "calls/good",
    "calls/repeated",
    "recursion/good",
    "recursion/mutual",
    "recursion/disconnected",
)
BUDGET = 768
ROOT = "app.main"
require = m.require


def recount(graph, full, brief):
    report = m.decode(full)
    compact = m.decode(brief)
    snap = report["current"]
    nodes = {n["id"]: n for n in m.decode(graph)["nodes"] if n["kind"] == "function"}
    require(
        0 < len(nodes) <= 32 and sorted(nodes) == sorted(snap["functions"]),
        "function inventory",
    )
    # Independent bounded reachability from every vertex, rather than SCC labels.
    reach = {key: set(node["calls"]) for key, node in nodes.items()}
    for key in nodes:
        for via in nodes:
            if key in reach[via]:
                reach[via].update(reach[key])
    counts = Counter()
    for key, node in nodes.items():
        reachable = key == ROOT or key in reach[ROOT]
        mutual = any(k != key and k in reach[key] and key in reach[k] for k in nodes)
        recursion = "mutual" if mutual else "self" if key in reach[key] else "none"
        if recursion != "none":
            counts[recursion + "-recursive"] += 1
        counts["reachable" if reachable else "disconnected"] += 1
        counts["effectful" if node["effects"] else "no-effects"] += 1
        counts["calls-local" if node["calls"] else "no-local-calls"] += 1
        body = node["body"]
        if (
            body["kind"] == "block"
            and not body["statements"]
            and (body.get("tail") or {}).get("kind") in ("int", "bool")
        ):
            counts["literal-body"] += 1
        post = node["ensures_graph"]
        if not post:
            counts[
                "missing-ensures" if node["requires_graph"] else "missing-contract"
            ] += 1
        elif all(c["kind"] == "bool" for c in post):
            counts["literal-only-ensures"] += 1
        else:
            counts["nonliteral-ensures"] += 1
        actual = snap["functions"][key]
        require(
            actual["reachable"] is reachable
            and actual["recursion"] == recursion
            and actual["local_calls"] == sorted(node["calls"]),
            "structural observation",
        )
    require(
        dict(counts) == snap["histogram"]
        and snap["graph"] == review.digest(graph)
        and compact["current"] == dict(total=len(nodes), histogram=dict(counts))
        and compact["full"] == review.digest(full)
        and len(brief) <= BUDGET,
        "histogram or digest mismatch",
    )
    expected = [[key, snap["functions"][key]] for key in sorted(nodes)]
    require(
        compact["rows"] == expected[: len(compact["rows"])]
        and len(expected) == len(compact["rows"]) + compact["omitted"],
        "prefix mismatch",
    )
    return dict(total=len(nodes), omitted=compact["omitted"], histogram=dict(counts))


def run(compiler):
    def pins():
        return dict(
            compiler=m.file_hash(compiler),
            scripts=shape.tools(),
            drivers={
                p.name: m.file_hash(p)
                for p in (
                    Path(__file__).resolve(),
                    Path(m.__file__),
                    Path(m.k.__file__),
                )
            },
        )

    tools = pins()
    counter = m.k.TokenCounter()
    tokens = [counter.identity(t) for t in m.k.PINNED_TOKENIZERS]
    require(
        tokens == m.decode((HERE / "edit-local.json").read_bytes())["tokenizers"],
        "tokenizer drift",
    )
    cases = {}
    for name in CASES:
        path = HERE / (name + ".spx")
        source = review.read(path, review.MAX_SOURCE)
        graph, tool = review.compile_snapshot(compiler, source, tools["compiler"])
        full = shape.render(shape.generate(compiler, path, ROOT))
        again = shape.generate(compiler, path, ROOT)
        brief = shape.render(again, BUDGET, prior=full)
        require(
            again["compiler"] == tool
            and again["current"]["source"] == review.digest(source)
            and review.read(path, review.MAX_SOURCE) == source,
            "input drift",
        )
        cases[name] = dict(
            **recount(graph, full, brief),
            costs={
                k: m.k.cost(counter, b)
                for k, b in (
                    ("source", source),
                    ("graph", graph),
                    ("full", full),
                    ("brief", brief),
                )
            },
        )
    require(tools == pins(), "tool drift")
    return dict(
        schema="semaprax.module-shape-cost.v1",
        authority="none",
        tools=tools,
        root=ROOT,
        budget=BUDGET,
        tokenizers=tokens,
        cases=cases,
        totals={
            form: {
                u: sum(row["costs"][form][u] for row in cases.values())
                for u in ("bytes", *m.k.PINNED_TOKENIZERS)
            }
            for form in ("source", "graph", "full", "brief")
        },
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    require(
        args.scratch.is_absolute() and args.scratch.is_dir(),
        "private absolute scratch required",
    )
    tempfile.tempdir = str(args.scratch)
    raw = review.encode(run(args.compiler))
    if args.verify:
        require(review.read(args.verify, review.MAX_REPORT) == raw, "shape cost drift")
    sys.stdout.buffer.write(raw)
