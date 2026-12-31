"""Reproduce the exact ordered clause trace on the original list implementation."""

from pathlib import Path
import tempfile

import regression
import review
from regression import require


def replay(compiler, binary, data, nodes, target, values, failure, events):
    require(regression.file_digest(compiler) == binary, "compiler changed")
    name = target["name"]
    require(name.isascii() and name.isidentifier(), "unsupported list target name")
    require(
        len(values) <= 8
        and all(type(x) is int and -(1 << 63) <= x < (1 << 63) for x in values),
        "invalid list argument",
    )
    literal = "[" + ", ".join(map(str, values)) + "]"
    suffix = review.digest(data + literal.encode())[7:23]
    selector = "proof.list.replay." + suffix
    wrapper = (
        data
        + f'\n@id("{selector}") fn spxListReplay{suffix}() -> i64 {{ let ignored = {name}({literal}); 0 }}\n'.encode()
    )
    require(len(wrapper) <= review.MAX_SOURCE, "wrapper too large")
    wire, found = review.compile_snapshot(compiler, wrapper)
    graph = review.decode(wire)
    indexed = {n["id"]: n for n in graph["nodes"]}
    # A wrapper borrowing a vector literal enables graph-wide loan metadata.
    # Only the canonical empty plan may appear on an existing declaration.
    empty = dict(
        kind="loan_plan",
        schema="semaprax.loan-plan.v1",
        loans=[],
        endpoints=[],
        edges=[],
    )
    for key, original in nodes.items():
        current = indexed.get(key, {})
        if "loans" not in original and current.get("loans") == empty:
            del current["loans"]
    require(
        found == binary
        and selector not in nodes
        and len(indexed) == len(graph["nodes"])
        and all(
            review.encode(indexed.get(key)) == review.encode(n)
            for key, n in nodes.items()
        ),
        "list wrapper changed proof inputs",
    )
    block = indexed[selector]["body"]["statements"][0]["value"]
    require(
        block["kind"] == "block" and len(block["statements"]) == 1,
        "invalid list argument binding",
    )
    binding = block["statements"][0]
    vector = binding["value"]
    call = block["tail"]
    require(
        vector["kind"] == "vec_constructor"
        and vector["count"] == len(values)
        and call["kind"] == "call"
        and call["args"][0]["place"]
        == dict(root=binding["binding"]["id"], projections=[])
        and call["callee"] == target["id"]
        and len(call["args"]) == 1
        and call["args"][0]["type_id"] == target["params"][0]["type_id"],
        "invalid list wrapper call",
    )
    with tempfile.TemporaryDirectory(prefix="list-witness-") as directory:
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
            code == 1
            and probe.read_bytes() == wrapper
            and regression.file_digest(compiler) == binary,
            "list trace refused or changed",
        )
    value = review.decode(raw, regression.LIMIT)
    require(
        value["schema"] == "semaprax.contract-trace.v1"
        and value["function"] == selector
        and value["dropped"] == 0
        and value["source"]
        == regression.framed(b"semaprax.interpret.source.v1", wrapper)
        and value["revision"] == graph["revision"]
        and review.encode(value["events"]) == review.encode(events)
        and review.encode(value["outcome"])
        == review.encode(dict(kind="failed", status=failure["status"])),
        "wrong list contract trace",
    )
    return dict(
        mode="interpreter_trace",
        args=[values],
        failure=failure,
        clause=failure["clause"],
        status=failure["status"],
        trace=review.digest(raw),
        wrapper=review.digest(wrapper),
    )
