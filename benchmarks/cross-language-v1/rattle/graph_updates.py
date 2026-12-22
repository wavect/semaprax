"""Measure checked impact, witness projection and static topology on a trusted checkout."""

import argparse
import gc
import json
from pathlib import Path
import statistics
import sys
import time
import tracemalloc
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from repair_context.common import TokenCounter  # noqa: E402


def source(value):
    rows = ["module probe;"]
    for i in range(255):
        body = f"f{i * 2 + 1}() + f{i * 2 + 2}()" if i < 127 else "leaf()"
        rows.append(f'@id("app.f{i:03}") fn f{i}() -> i64 {{ {body} }}')
    rows.append(f'@id("app.leaf") fn leaf() -> i64 {{ {value} }}')
    rows.append('@id("app.main") fn main() -> i64 { f0() }')
    return ("\n".join(rows) + "\n").encode()


def impact_cost(compiler, *, distinct=False):
    import impact
    import review

    old, new = source(1), source(2)
    if distinct:
        # Every root is its own seed. No two witnesses can be coalesced.
        new = old.replace(b"{ leaf() }", b"{ leaf() + 1 }")
    roots = review.encode([f"app.f{i:03}" for i in range(127, 255)])
    a, binary = review.compile_snapshot(compiler, old)
    b, _ = review.compile_snapshot(compiler, new, binary)
    runs = []
    baseline = None
    for _ in range(5):
        start = time.perf_counter_ns()
        full = impact.compare(a, old, b, new, binary, roots)
        runs.append((time.perf_counter_ns() - start) / 1e6)
        if baseline is not None and full != baseline:
            raise ValueError("unstable impact")
        baseline = full
    document = json.loads(full)
    if document["selected"] != 128 or any(
        row[side]["distance"] != (0 if distinct else 1)
        for row in document["roots"]
        for side in ("old", "new")
    ):
        raise ValueError("impact witness mismatch")
    result = dict(receipt=review.digest(full), median_ms=statistics.median(runs))
    counter = TokenCounter()
    for name in ("brief", "packed_brief"):
        render = getattr(impact, name, None)
        if render is None:
            continue
        wire = render(full, review.MAX_REPORT)
        short = json.loads(render(full, 4096))
        if name == "brief":
            result["brief_digest"] = review.digest(wire)
            count = len(short["roots"])
        else:
            from test_impact_packed import unpack

            if review.encode(unpack(json.loads(wire))) != impact.brief(
                full, review.MAX_REPORT
            ):
                raise ValueError("packed impact differs")
            count = len(short[-1])
        result[name] = dict(
            bytes=len(wire),
            o200k_base=counter.count(wire, "o200k_base"),
            roots_at_4096=count,
        )
    return result


def projected_graph(edges, owners):
    """Build a bounded static graph for an isolated traversal measurement."""
    import capability_paths as paths
    import review
    from test_review import function, graph

    calls = []
    nodes = []
    for name, targets in edges.items():
        node = function(name, *targets)
        node["body"]["children"] = [dict(kind="call", callee=t) for t in targets]
        if name in owners:
            op = "core.host.file-read"
            node["body"]["host"] = dict(
                id=name, kind="host_command_call", operation=op, args=[]
            )
            calls.append(
                dict(function=name, expression=name, operation=op, effect="fs.read")
            )
        nodes.append(node)
    module = dict(
        graph(*nodes),
        schema="semaprax.graph.v41",
        permits=["fs.read"],
        filesystem=dict(schema="semaprax.filesystem.v1", calls=calls),
    )
    return paths.checked_graph(review.encode(module), b"synthetic", "fixture")


def traversal_cost():
    import capability_paths as paths
    import capability_topology as topology
    import review

    # A long shared prefix followed by many tails. Isolate traversal from
    # decoding and validating the already prepared synthetic input.
    edges = {f"p{i}": [f"p{i + 1}"] for i in range(199)}
    edges["p199"] = [f"t{i}" for i in range(2048)]
    edges.update({f"t{i}": [] for i in range(2048)})
    graph = projected_graph(edges, {"t0"})
    with patch.object(paths, "checked_graph", return_value=graph):
        gc.collect()
        tracemalloc.start()
        try:
            witnesses = paths.project(b"", b"", "", ["p0"])
            peak = tracemalloc.get_traced_memory()[1]
        finally:
            tracemalloc.stop()
    winner = witnesses["roots"][0]["capabilities"][0]["witness"]
    if winner["path"] != [f"p{i}" for i in range(200)] + ["t0"]:
        raise ValueError("wrong site path")

    roots = [f"r{i:02}" for i in range(64)]
    graph = projected_graph({**{r: ["leaf"] for r in roots}, "leaf": []}, {"leaf"})
    visits = 0
    original = paths.require

    def counted(ok, message):
        nonlocal visits
        if message == "topology work exceeds limit":
            visits += 1
        original(ok, message)

    with (
        patch.object(paths, "checked_graph", return_value=graph),
        patch.object(paths, "require", counted),
    ):
        _, rows = topology.topology(b"", b"", "", roots)
    if not visits or [r["effects"][0]["edges"] for r in rows] != [
        [[r, "leaf"]] for r in roots
    ]:
        raise ValueError("wrong topology")
    return dict(
        peak_bytes=peak,
        closure_visits=visits,
        paths=review.digest(review.encode(witnesses)),
        topology=review.digest(review.encode(rows)),
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument(
        "--review-dir",
        type=Path,
        default=HERE.parents[2] / "scripts/graph_review",
        help="Directory of trusted Python review modules to execute",
    )
    parser.add_argument(
        "--baseline", type=Path, help="Local output from the earlier revision"
    )
    args = parser.parse_args()
    sys.path.insert(0, str(args.review_dir.resolve(strict=True)))
    result = dict(
        impact=impact_cost(args.compiler.resolve(strict=True)),
        distinct=impact_cost(args.compiler.resolve(strict=True), distinct=True),
        traversal=traversal_cost(),
    )
    if args.baseline:
        previous = json.loads(args.baseline.read_bytes())
        for part, fields in (
            ("impact", ("receipt", "brief_digest")),
            ("distinct", ("receipt", "brief_digest")),
            ("traversal", ("paths", "topology")),
        ):
            for field in fields:
                if result[part][field] != previous[part][field]:
                    raise ValueError(f"{field} changed")
    print(json.dumps(result, sort_keys=True))


if __name__ == "__main__":
    main()
