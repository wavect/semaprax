"""Interpreter replay for an adapter instance applied to a singleton."""

from pathlib import Path
import tempfile

import regression
import review
from regression import require


def replay(compiler, binary, data, nodes, instance, callback, x, expected):
    adapter = nodes[instance["template"]]
    require(type(x) is int and -(1 << 63) <= x < (1 << 63), "invalid list witness")
    for name in (adapter["name"], callback["name"]):
        require(name.isascii() and name.isidentifier(), "unsupported list witness name")
    suffix = review.digest(data + review.encode([instance["id"], callback["id"], x]))[
        7:23
    ]
    selector = "proof.law.replay." + suffix
    wrapper = (
        data
        + f'''
@id("{selector}") fn spxLawReplay{suffix}() -> i64 {{
    let values = vec_push<i64>(vec_with_capacity<i64>(1usize), {x});
    let resultList = {adapter["name"]}<i64>(values, {callback["name"]});
    i64_from_usize(vec_len<i64>(resultList))
}}
'''.encode()
    )
    require(len(wrapper) <= review.MAX_SOURCE, "witness too large")
    wire, found = review.compile_snapshot(compiler, wrapper)
    graph = review.decode(wire)
    indexed = {n["id"]: n for n in graph["nodes"]}
    require(
        found == binary
        and selector not in nodes
        and len(indexed) == len(graph["nodes"])
        and all(
            review.encode(indexed.get(key)) == review.encode(n)
            for key, n in nodes.items()
        ),
        "adapter replay changed graph",
    )
    call = indexed[selector]["body"]["statements"][1]["value"]
    require(
        call["kind"] == "call_instance"
        and call["instance"] == instance["instance"]
        and call["template"] == adapter["id"]
        and call["args"][1]["kind"] == "function_reference"
        and call["args"][1]["target"] == callback["id"],
        "wrong adapter target",
    )
    with tempfile.TemporaryDirectory(prefix="list-law-") as directory:
        work = Path(directory)
        probe = work / "probe.spx"
        probe.write_bytes(wrapper)
        code, raw = regression.run(
            work,
            [
                compiler,
                "interpret",
                "probe.spx",
                "--function",
                selector,
                "--contract-trace",
            ],
        )
        require(
            probe.read_bytes() == wrapper
            and regression.file_digest(compiler) == binary,
            "list witness drift",
        )
    value = review.decode(raw, regression.LIMIT)
    require(
        code == int(expected["kind"] == "failed")
        and value["schema"] == "semaprax.contract-trace.v1"
        and value["source"]
        == regression.framed(b"semaprax.interpret.source.v1", wrapper)
        and value["function"] == selector
        and value["revision"] == graph["revision"]
        and not value["events"]
        and value["dropped"] == 0
        and review.encode(value["outcome"]) == review.encode(expected),
        "list law witness mismatch",
    )
    return dict(
        mode="interpreter_trace",
        args=[[x]],
        status=expected.get("status", expected),
        outcome=expected,
        wrapper=review.digest(wrapper),
        trace=review.digest(raw),
    )
