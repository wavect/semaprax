"""Capture the reachable callable slice for a refinement comparison."""

from collections import deque
import re
import subprocess
import tempfile

import call_inventory
import prove_body
import prove_calls
import review
from regression import require


def outline_span(compiler, raw, expected, root, name):
    """Obtain a digest-bound top-level function span from the trusted compiler."""
    require(review._file_digest(compiler) == expected, "compiler drift")

    def identity():
        # Executing or hashing the compiler can legitimately update atime.
        info = compiler.stat()
        return (
            info.st_dev,
            info.st_ino,
            info.st_size,
            info.st_mtime_ns,
            info.st_ctime_ns,
        )

    before = identity()
    with (
        tempfile.TemporaryDirectory(prefix="spx-outline-") as work,
        tempfile.TemporaryFile() as output,
    ):
        result = subprocess.run(
            [compiler, "editor-buffer", "outline"],
            input=raw,
            stdout=output,
            stderr=subprocess.DEVNULL,
            cwd=work,
            env={"LC_ALL": "C"},
            timeout=60,
        )
        output.seek(0)
        data = output.read(review.MAX_REPORT + 1)
    require(
        result.returncode == 0 and len(data) <= review.MAX_REPORT, "outline refused"
    )
    require(
        identity() == before and review._file_digest(compiler) == expected,
        "compiler drift",
    )
    return outline_selection(raw, review.decode(data), root, name)


def outline_selection(raw, doc, root, name):
    require(
        type(doc) is dict
        and set(doc) == {"schema", "operation", "source_sha256", "projection"}
        and doc["schema"] == "semaprax.editor-buffer.v1"
        and doc["operation"] == "outline"
        and doc["source_sha256"] == review.digest(raw),
        "invalid outline envelope",
    )
    projection = doc["projection"]
    require(
        type(projection) is dict
        and set(projection) == {"schema", "declarations"}
        and projection["schema"] == "semaprax.outline.v1"
        and type(projection["declarations"]) is list,
        "invalid outline projection",
    )
    require(
        all(
            type(row) is dict and type(row.get("id")) is str
            for row in projection["declarations"]
        ),
        "invalid outline entry",
    )
    matches = [r for r in projection["declarations"] if r["id"] == root]
    require(len(matches) == 1, "invalid outline identity")
    row = matches[0]
    require(
        set(row)
        == {"id", "kind", "name", "start", "end", "name_start", "name_end", "children"}
        and row["kind"] == "function"
        and row["name"] == name
        and row["children"] == [],
        "invalid outline function",
    )
    a, b, na, nb = (row[k] for k in ("start", "end", "name_start", "name_end"))
    require(
        all(type(x) is int for x in (a, b, na, nb))
        and 0 <= a <= na < nb < b <= len(raw)
        and raw[na:nb] == name.encode()
        and raw[b - 1 : b] == b"}",
        "invalid outline span",
    )
    header = raw[a:na]
    require(
        re.fullmatch(rb"fn[ \t]+", header) is not None, "unsupported compact header"
    )
    tail = raw[nb : b - 1]
    match = re.match(rb"[ \t]*\([^(){}\"'/\r\n]*\)[^{}\"'/]*\{", tail)
    require(match is not None, "unsupported compact header")
    return nb + match.end(), b - 1


def variant(raw, node, arguments, value, span=None):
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
    require(
        b"\r" not in raw.replace(b"\r\n", b"")
        and not (b"\r\n" in raw and b"\n" in raw.replace(b"\r\n", b"")),
        "mixed line endings",
    )
    newline = "\r\n" if b"\r\n" in raw else "\n"
    pattern = (
        rb"(?m)^fn[ \t]+"
        + re.escape(name.encode())
        + rb"[ \t]*\([^{}\n]*\)[^{}\n]*\n(?:[ \t]+(?:requires|ensures) [^{}\n]*\n)*\{\n"
    )
    if span is None:
        normalized = raw.replace(b"\r\n", b"\n")
        matches = list(re.finditer(pattern, normalized))
        require(len(matches) == 1, "expected one multiline witness function")
        end = re.compile(rb"(?m)^\}[ \t]*$").search(normalized, matches[0].end())
        require(end is not None, "missing witness function closing brace")

        def offset(i):
            return i + (normalized[:i].count(b"\n") if newline == "\r\n" else 0)

        start, finish = offset(matches[0].end()), offset(end.start())
    else:
        start, finish = span
        require(
            0 < start <= finish < len(raw)
            and raw[start - 1 : start] == b"{"
            and raw[finish : finish + 1] == b"}",
            "invalid witness span",
        )
    tests = [f"{param} == {arg}" for param, arg in zip(names, arguments, strict=True)]
    when = " && ".join(tests) or "true"
    prefix = (
        f"    if {when} {{ {value} }} else {{{newline}"
        if span is None
        else f"if {when} {{ {value} }} else {{"
    )
    suffix = f"    }}{newline}" if span is None else "}"
    edits = [dict(offset=start, insert=prefix), dict(offset=finish, insert=suffix)]
    data = (
        raw[:start]
        + prefix.encode()
        + raw[start:finish]
        + suffix.encode()
        + raw[finish:]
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


def snapshot(
    compiler, raw, expected_compiler, root, *, bitwise=False, inline=False, affine=False
):
    graph_raw, binary = review.compile_snapshot(compiler, raw, expected_compiler)
    require(binary == expected_compiler, "compiler drift")
    graph = review.decode(graph_raw)
    if inline:
        import verify_contracts

        verify_contracts.require_inline_graph(graph)
    import call_eval

    nodes, templates = call_inventory.inventory(
        graph,
        allow_bitwise=bitwise,
        scalar_matches=bitwise and graph.get("schema") == "semaprax.graph.v16",
    )
    builtins = call_eval.BITWISE if bitwise else frozenset()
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
            - builtins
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
    if affine:
        import fold_contracts

        require(not inline and not templates and bitwise, "invalid affine profile")
        # Only reachable leaves can contribute to this root's proof. Never
        # borrow a summary from a different snapshot or from prior evidence.
        info["affine_folds"] = (
            fold_contracts.summaries(graph, {key: nodes[key] for key in paths})
            if not cycle
            else {}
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
