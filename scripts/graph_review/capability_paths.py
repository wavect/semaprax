"""Bounded, checked filesystem operation witnesses for explicit roots."""

import argparse
from collections import deque
from pathlib import Path
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import impact  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402

OPS = {"core.host.file-read": "fs.read", "core.host.file-write-new": "fs.write"}
PURE_LEAVES = frozenset({"core.bytes.len"})
# A deliberately closed expression/statement subset. Expanding it requires
# inspecting the compiler projection and adding matching regression controls.
KINDS = frozenset(
    {
        "block",
        "let",
        "int",
        "bool",
        "usize",
        "array_u8",
        "binary",
        "byte_view",
        "call",
        "host_command_call",
    }
)
SCHEMAS = {"semaprax.graph.v10", "semaprax.graph.v15", "semaprax.graph.v41"}
MAX_ROOTS = 64
MAX_SITES = 4096


def require(ok, message):
    if not ok:
        raise ValueError(message)


def decode(data):
    return review.decode(data)


def roots_bytes(data):
    roots = impact.roots_from_bytes(data)
    require(len(roots) <= MAX_ROOTS, "too many roots")
    return roots


def checked_graph(data, source, binary, *, allow_plain_place=False):
    require(len(data) <= review.MAX_GRAPH, "graph too large")
    graph = decode(data)
    require(
        type(graph) is dict
        and graph.get("schema") in SCHEMAS
        and graph.get("view") == {"kind": "module"}
        and type(graph.get("nodes")) is list
        and type(graph.get("revision")) is str
        and re.fullmatch(r"sha256:[0-9a-f]{64}", graph["revision"]),
        "unsupported module graph",
    )
    require(len(graph["nodes"]) <= review.MAX_FUNCTIONS, "too many nodes")
    permits = review.names(graph, "permits")
    nodes = {}
    declarations = set()
    for node in graph["nodes"]:
        require(type(node) is dict and type(node.get("kind")) is str, "invalid node")
        require(node.get("id") not in PURE_LEAVES, "builtin identity collision")
        if node["kind"] in (
            "function_template",
            "function_instance",
            "interface",
            "import",
        ):
            raise ValueError("unsupported callable form")
        if node["kind"] != "function":
            name = node.get("id")
            if type(name) is str and name:
                require(name not in declarations, "duplicate declaration identity")
                declarations.add(name)
            require(
                node["kind"]
                in ("record", "field", "variant", "variant_case", "case_field"),
                "unsupported graph node",
            )
            continue
        name = node.get("id")
        require(
            type(name) is str and name and name not in nodes,
            "invalid function identity",
        )
        require(name not in declarations, "duplicate declaration identity")
        declarations.add(name)
        require(type(node.get("persistent")) is bool, "invalid persistence")
        review.names(node, "effects")
        review.names(node, "calls")
        require(
            type(node.get("body")) is dict
            and type(node.get("requires_graph")) is list
            and type(node.get("ensures_graph")) is list,
            "invalid function expressions",
        )
        nodes[name] = node
    require(nodes, "no functions")
    for node in nodes.values():
        require(
            all(
                callee in nodes or callee in PURE_LEAVES
                for callee in review.names(node, "calls")
            ),
            "unsupported call target",
        )
    expression_sites = set()
    expression_ids = set()
    for name, node in nodes.items():
        observed_calls = set()
        stack = [node["body"], node["requires_graph"], node["ensures_graph"]]
        while stack:
            item = stack.pop()
            if type(item) is list:
                stack.extend(item)
            elif type(item) is dict:
                kind = item.get("kind")
                require(
                    kind is None
                    or kind in KINDS
                    or (allow_plain_place and kind == "place"),
                    "unsupported expression or statement kind",
                )
                if kind == "place":
                    place = item.get("place")
                    require(
                        type(place) is dict
                        and type(place.get("root")) is str
                        and bool(place["root"])
                        and place.get("projections") == [],
                        "unsupported place expression",
                    )
                if kind == "call":
                    require(
                        type(item.get("callee")) is str
                        and (item["callee"] in nodes or item["callee"] in PURE_LEAVES),
                        "invalid direct call",
                    )
                    observed_calls.add(item["callee"])
                if kind == "host_command_call":
                    op, expr = item.get("operation"), item.get("id")
                    require(
                        op in OPS and type(expr) is str and expr,
                        "unsupported host operation",
                    )
                    site = (name, expr, op, OPS[op])
                    require(
                        (name, expr) not in expression_ids, "duplicate host expression"
                    )
                    expression_ids.add((name, expr))
                    expression_sites.add(site)
                    require(len(expression_sites) <= MAX_SITES, "too many host sites")
                stack.extend(item.values())
        require(
            observed_calls == set(review.names(node, "calls")),
            "direct call inventory mismatch",
        )
    fs = graph.get("filesystem")
    if graph["schema"] == "semaprax.graph.v41":
        require(
            type(fs) is dict
            and fs.get("schema") == "semaprax.filesystem.v1"
            and type(fs.get("calls")) is list,
            "missing filesystem facts",
        )
        facts = set()
        fact_ids = set()
        for row in fs["calls"]:
            require(
                type(row) is dict
                and type(row.get("function")) is str
                and row["function"] in nodes
                and type(row.get("expression")) is str
                and row["expression"]
                and row.get("operation") in OPS
                and row.get("effect") == OPS[row["operation"]],
                "invalid filesystem fact",
            )
            site = (row["function"], row["expression"], row["operation"], row["effect"])
            identity = (row["function"], row["expression"])
            require(identity not in fact_ids, "duplicate filesystem fact")
            fact_ids.add(identity)
            facts.add(site)
        require(facts == expression_sites and facts, "filesystem facts mismatch")
    else:
        require(fs is None and not expression_sites, "unexpected host operations")
    return (
        dict(
            graph_schema=graph["schema"],
            revision=graph["revision"],
            source=review.digest(source),
            graph=review.digest(data),
            compiler=binary,
            permits=permits,
        ),
        nodes,
        sorted(expression_sites),
    )


def project(data, source, binary, roots, *, absent_ok=False):
    meta, nodes, sites = checked_graph(data, source, binary)
    by_function = {name: [] for name in nodes}
    for function, expr, op, effect in sites:
        by_function[function].append(dict(expression=expr, operation=op, effect=effect))
    for values in by_function.values():
        values.sort(key=lambda site: (site["operation"], site["expression"]))
    adjacency = {
        name: [
            target
            for target in review.names(node, "calls")
            if target not in PURE_LEAVES
        ]
        for name, node in nodes.items()
    }
    results = []
    for root in roots:
        if root not in nodes:
            require(absent_ok, "unknown root")
            results.append(dict(id=root, present=False, declared=None, capabilities=[]))
            continue
        require(nodes[root]["persistent"] is True, "root must have persistent identity")
        queue = deque([root])
        predecessors = {root: None}
        depths = {root: 1}
        winners = {}
        while queue:
            name = queue.popleft()
            for site in by_function[name]:
                winners.setdefault(site["effect"], (name, site))
            for target in adjacency[name]:
                if target not in predecessors:
                    require(depths[name] < review.MAX_DEPTH, "call path exceeds limit")
                    predecessors[target] = name
                    depths[target] = depths[name] + 1
                    queue.append(target)
        witnesses = {}
        for effect, (name, site) in winners.items():
            path = []
            current = name
            while current is not None:
                path.append(current)
                current = predecessors[current]
            path.reverse()
            witnesses[effect] = dict(
                path=path,
                function=name,
                expression=site["expression"],
                operation=site["operation"],
            )
        results.append(
            dict(
                id=root,
                present=True,
                declared=review.names(nodes[root], "effects"),
                capabilities=[
                    dict(effect=k, witness=witnesses[k]) for k in sorted(witnesses)
                ],
            )
        )
    return dict(**meta, roots=results)


def generate(compiler, source_path, roots_path, scratch):
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    source = review.read(source_path, review.MAX_SOURCE)
    roots_wire = review.read(roots_path, impact.MAX_INVENTORY)
    roots = roots_bytes(roots_wire)
    prev = tempfile.tempdir
    try:
        tempfile.tempdir = str(scratch)
        graph, binary = review.compile_snapshot(compiler, source)
        result = project(graph, source, binary, roots)
        repeat, binary2 = review.compile_snapshot(compiler, source)
        require(repeat == graph and binary2 == binary, "graph drift")
    finally:
        tempfile.tempdir = prev
    require(
        review.read(source_path, review.MAX_SOURCE) == source
        and review.read(roots_path, impact.MAX_INVENTORY) == roots_wire
        and regression.file_digest(compiler) == binary,
        "input drift",
    )
    wire = review.encode(
        dict(
            schema="semaprax.filesystem-capability-paths.v1",
            authority="none",
            inventory=review.digest(roots_wire),
            **result,
            nonclaims=[
                "static_sites_not_execution",
                "filesystem_v1_only",
                "no_grant_or_enforcement",
            ],
        )
    )
    require(len(wire) <= review.MAX_REPORT, "report too large")
    return wire


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for key in ("compiler", "source", "roots", "scratch"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    try:
        old = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        wire = generate(args.compiler, args.source, args.roots, args.scratch)
        require(old is None or old == wire, "stale receipt")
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
        print(f"capability paths refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
