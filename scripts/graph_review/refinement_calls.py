"""Capture the reachable callable slice for a refinement comparison."""

from collections import deque
import re

import call_inventory
import prove_body
import prove_calls
import review
from regression import require


def variant(raw, node, arguments, value):
    """Insert a private conditional around the original block, in byte order."""
    name = node["name"]
    names = [p["name"] for p in node["params"]]
    require(
        all(n.isascii() and n.isidentifier() for n in [name, *names]),
        "unsupported witness function spelling",
    )
    require(
        all(
            re.fullmatch(r"true|false|0|-?[1-9][0-9]{0,18}", text)
            for text in [*arguments, value]
        ),
        "invalid example literal",
    )
    pattern = (
        rb"(?m)^fn[ \t]+"
        + re.escape(name.encode())
        + rb"[ \t]*\([^{}\n]*\)[^{}\n]*\n(?:[ \t]+(?:requires|ensures) [^{}\n]*\n)*\{\n"
    )
    matches = list(re.finditer(pattern, raw))
    require(len(matches) == 1, "expected one multiline witness function")
    start = matches[0].end()
    end = re.compile(rb"(?m)^\}[ \t]*$").search(raw, start)
    require(end is not None, "missing witness function closing brace")
    tests = [f"{param} == {arg}" for param, arg in zip(names, arguments, strict=True)]
    when = " && ".join(tests) or "true"
    prefix = f"    if {when} {{ {value} }} else {{\n"
    suffix = "    }\n"
    edits = [dict(offset=start, insert=prefix), dict(offset=end.start(), insert=suffix)]
    data = (
        raw[:start]
        + prefix.encode()
        + raw[start : end.start()]
        + suffix.encode()
        + raw[end.start() :]
    )
    return data, edits


def same_contract(nodes, alternate, root):
    """The root body and its compiler-derived cleanup plan may change."""
    require(nodes.keys() == alternate.keys() and root in nodes, "callable set drift")
    for key, node in nodes.items():
        other = alternate[key]
        if key == root:
            node, other = (
                {k: v for k, v in entry.items() if k not in ("body", "cleanup")}
                for entry in (node, other)
            )
        require(
            review.encode(node) == review.encode(other),
            "witness changed contract or dependency",
        )


def snapshot(compiler, raw, expected_compiler, root):
    graph_raw, binary = review.compile_snapshot(compiler, raw, expected_compiler)
    require(binary == expected_compiler, "compiler drift")
    graph = review.decode(graph_raw)
    nodes, templates = call_inventory.inventory(graph)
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
    require(
        type(root) is str
        and root in nodes
        and nodes[root].get("persistent") is True
        and nodes[root].get("identity_origin") == "explicit"
        and "template" not in nodes[root],
        "root must be an explicit persistent ordinary function",
    )
    paths = {root: [root]}
    edges = {}
    queue = deque([root])
    while queue:
        key = queue.popleft()
        node = nodes[key]
        edges[key] = sorted(
            set(
                prove_calls.dependencies(
                    [node["requires_graph"], node["body"], node["ensures_graph"]]
                )
            )
        )
        for target in edges[key]:
            if target not in paths:
                paths[target] = paths[key] + [target]
                queue.append(target)
    # DFS is bounded by the callable limit and sorted edges make the witness stable.
    state, stack, cycle = {}, [], None

    def visit(key):
        nonlocal cycle
        state[key] = 1
        stack.append(key)
        for target in edges[key]:
            if state.get(target) == 1:
                cycle = stack[stack.index(target) :] + [target]
                return True
            if not state.get(target) and visit(target):
                return True
        stack.pop()
        state[key] = 2
        return False

    visit(root)
    instances = {
        key: dict(
            template=nodes[key]["template"],
            instance=nodes[key]["instance"],
            type_arguments=[
                call_inventory.scalar(t) for t in nodes[key]["type_arguments"]
            ],
        )
        for key in sorted(paths)
        if "template" in nodes[key]
    }
    info = dict(
        schema=graph["schema"],
        compiler=binary,
        revision=graph["revision"],
        graph=review.digest(graph_raw),
        source=review.digest(raw),
    )
    return (
        info,
        nodes,
        dict(
            root=root,
            edges=dict(sorted(edges.items())),
            paths=dict(sorted(paths.items())),
            instances=instances,
            cycle=cycle,
        ),
    )
