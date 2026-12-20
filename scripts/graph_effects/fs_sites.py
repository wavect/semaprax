"""Inventory exact file-read-text call sites without assigning numeric bounds."""

import argparse
from collections import deque
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "capability_inventory"))
import inventory  # noqa: E402
import review  # noqa: E402

OP = "core.host.file-read-text"


def require(value, message):
    if not value:
        raise ValueError(message)


def build(data, source, binary, root):
    # The independent declaration inventory validates this graph profile.
    checked = inventory.json.loads(inventory.build(data, source, binary))
    graph = inventory.json.loads(data)
    nodes = {n["id"]: n for n in graph["nodes"] if n.get("kind") == "function"}
    all_declared = {
        n.get("id")
        for n in graph["nodes"]
        if n.get("kind") in ("function", "interface", "import")
    }
    require(
        root in nodes
        and nodes[root].get("persistent") is True
        and OP not in all_declared,
        "invalid root or ambiguous primitive",
    )
    queue, seen, sites, problems, visits = (
        deque([(root, [root])]),
        set(),
        [],
        set(checked["unexamined_kinds"]),
        0,
    )
    queued, expr_ids = {root}, set()
    while queue:
        owner, path = queue.popleft()
        if owner in seen:
            continue
        seen.add(owner)
        require(len(path) <= 128 and len(seen) <= 4096, "call traversal bound")
        node = nodes[owner]
        if node.get("persistent") is not True:
            problems.add("nonpersistent_function")
        effects = inventory.names(node, "effects")
        edges = []

        def visit(expr, depth=0):
            nonlocal visits
            visits += 1
            require(
                visits <= 32768
                and depth <= 128
                and type(expr) is dict
                and type(expr.get("kind")) is str
                and type(expr.get("id")) is str
                and expr["id"],
                "invalid or excessive expression",
            )
            require(expr["id"] not in expr_ids, "duplicate expression identity")
            expr_ids.add(expr["id"])
            kind = expr["kind"]
            if kind in ("int", "int32", "uint8", "usize", "bool", "string", "array_u8"):
                return
            if kind == "place":
                place = expr.get("place")
                require(
                    type(place) is dict and type(place.get("projections")) is list,
                    "invalid place",
                )
                if place["projections"]:
                    problems.add("projected_place")
                return
            if kind == "byte_view":
                if expr.get("operation") not in (
                    "core.string.as-str",
                    "core.array-u8.as-slice",
                ):
                    problems.add("unsupported_byte_view")
                place = expr.get("place")
                if type(place) is not dict or place.get("projections") != []:
                    problems.add("unsupported_byte_view_place")
                return
            if kind == "unary":
                visit(expr["value"], depth + 1)
            elif kind == "binary":
                visit(expr["left"], depth + 1)
                visit(expr["right"], depth + 1)
            elif kind == "if":
                for key in ("condition", "then", "else"):
                    visit(expr[key], depth + 1)
            elif kind == "block":
                require(type(expr.get("statements")) is list, "invalid block")
                for statement in expr["statements"]:
                    require(type(statement) is dict, "invalid statement")
                    if statement.get("kind") in ("let", "assign", "copy_discard"):
                        visit(statement["value"], depth + 1)
                    elif statement.get("kind") == "while":
                        problems.add("loop")
                        visit(statement["condition"], depth + 1)
                        visit(statement["body"], depth + 1)
                    else:
                        problems.add("unsupported_statement")
                visit(expr["tail"], depth + 1)
            elif kind == "call":
                target, args = expr.get("callee"), expr.get("args")
                require(
                    type(target) is str and target and type(args) is list,
                    "invalid call",
                )
                for arg in args:
                    visit(arg, depth + 1)
                if target == OP:
                    require(
                        expr.get("type_id") == "string"
                        and expr.get("ownership_mode") == "own"
                        and len(args) == 1
                        and args[0].get("type_id") == "str"
                        and args[0].get("ownership_mode") == "borrow",
                        "invalid file-read primitive shape",
                    )
                    require("fs.read" in effects, "missing exact fs.read declaration")
                    sites.append(
                        dict(
                            owner=owner,
                            path=path,
                            expression=expr["id"],
                            operation=OP,
                            required_effect="fs.read",
                        )
                    )
                elif target in nodes:
                    edges.append(target)
                elif target != "core.string.len":
                    problems.add("unclassified_call:" + target)
            else:
                problems.add("unsupported_expression:" + kind)

        for field in ("requires_graph", "ensures_graph"):
            require(type(node.get(field)) is list, "invalid contract list")
            for expr in node[field]:
                visit(expr)
        visit(node["body"])
        for target in sorted(set(edges)):
            if target not in queued:
                queued.add(target)
                queue.append((target, path + [target]))
    report = dict(
        schema="semaprax.fs-read-sites.v1",
        authority="none",
        compiler=binary,
        source=review.digest(source),
        graph=review.digest(data),
        revision=graph["revision"],
        root=root,
        complete=not problems,
        unknown=sorted(problems),
        sites=sites,
        numeric_bound="unknown",
        nonclaims=["no_io_execution", "no_runtime_budget", "no_aliasing"],
    )
    wire = review.encode(report)
    require(len(wire) <= review.MAX_REPORT, "report exceeds limit")
    return wire


def generate(compiler, source_path, root, scratch):
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    source = review.read(source_path, review.MAX_SOURCE)
    binary = inventory.regression.file_digest(compiler)
    tool_paths = [
        Path(__file__).resolve(),
        Path(inventory.__file__).resolve(),
        Path(review.__file__).resolve(),
        Path(inventory.regression.__file__).resolve(),
    ]
    tool_hashes = {
        path.name: inventory.regression.file_digest(path) for path in tool_paths
    }
    previous = tempfile.tempdir
    try:
        tempfile.tempdir = str(scratch)
        graph, got = review.compile_snapshot(compiler, source)
        require(got == binary, "compiler drift")
        doc = inventory.json.loads(build(graph, source, binary, root))
        doc["tools"] = tool_hashes
        wire = review.encode(doc)
        require(len(wire) <= review.MAX_REPORT, "report exceeds limit")
        again, got = review.compile_snapshot(compiler, source)
        require(got == binary and again == graph, "checked graph drift")
    finally:
        tempfile.tempdir = previous
    require(
        source == review.read(source_path, review.MAX_SOURCE)
        and inventory.regression.file_digest(compiler) == binary
        and {path.name: inventory.regression.file_digest(path) for path in tool_paths}
        == tool_hashes,
        "input drift",
    )
    return wire


def main():
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    p.add_argument("--compiler", type=Path, required=True)
    p.add_argument("--source", type=Path, required=True)
    p.add_argument("--root", required=True)
    p.add_argument("--scratch", type=Path, required=True)
    p.add_argument("--verify", type=Path)
    a = p.parse_args()
    try:
        prior = review.read(a.verify, review.MAX_REPORT) if a.verify else None
        wire = generate(a.compiler, a.source, a.root, a.scratch)
        require(prior is None or prior == wire, "stale site receipt")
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
        print(f"fs site review refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
