"""Reproduce the exact ordered clause trace on the original list implementation."""

from pathlib import Path
import tempfile

import regression
import review
from regression import require


TEXT_VECTOR = "nominal:8:core.vec:1:6:string"
VECTOR = "nominal:8:core.vec:1:3:i64"
# Each text is one nested push, well inside the parser's 128 source levels.
MAX_TEXTS = 24


class ReplayBudget(ValueError):
    """A replay limit was reached before any disagreement was observed."""


def exhausted(value, events, outcome):
    """Recognize an authenticated trace that stopped early but agrees so far.

    The interpreter drops every event after the first one it cannot hold, so a
    truncated trace must be a prefix. Anything else is a mismatch.
    """
    seen, dropped = value["events"], value["dropped"]
    if type(seen) is not list or type(dropped) is not int or dropped < 0:
        return False
    if review.encode(seen) != review.encode(events[: len(seen)]):
        return False
    count = len(seen) + dropped
    if value["outcome"] in (
        dict(kind="fuel_exhausted"),
        dict(kind="call_depth_exceeded"),
    ):
        return count <= len(events)
    return (
        dropped > 0
        and count == len(events)
        and review.encode(value["outcome"]) == review.encode(outcome)
    )


def integer(value, expected):
    def checked(node, kind, fields):
        require(
            type(node) is dict
            and set(node) == {"id", "type_id", "ownership_mode", "kind", *fields}
            and type(node["id"]) is str
            and node["id"]
            and node["type_id"] == "i64"
            and node["kind"] == kind
            and node["ownership_mode"] == "value",
            "invalid list integer",
        )

    if type(value) is dict and value.get("kind") == "unary":
        checked(value, "unary", {"op", "value"})
        require(value["op"] == "-" and -(1 << 63) < expected < 0, "invalid list sign")
        expected = -expected
        value = value["value"]
    require(expected >= 0 or expected == -(1 << 63), "noncanonical list sign")
    checked(value, "int", {"value"})
    require(value["value"] == str(expected), "wrong list integer")


def check_vector(vector, values):
    """Authenticate the entire compiler-emitted vector constructor chain."""
    try:
        return _check_vector(vector, values)
    except (KeyError, IndexError, TypeError, AttributeError) as error:
        raise ValueError("invalid list constructor") from error


def _check_vector(vector, values):
    def need(ok):
        require(ok, "invalid list constructor")

    def expr(value, kind, ty, ownership, fields):
        need(
            type(value) is dict
            and set(value) == {"id", "kind", "type_id", "ownership_mode", *fields}
            and type(value["id"]) is str
            and bool(value["id"])
            and value["kind"] == kind
            and value["type_id"] == ty
            and value["ownership_mode"] == ownership
        )
        return value

    def place(value, identity):
        value = expr(value, "place", VECTOR, "own", {"place"})
        need(value["place"] == {"root": identity, "projections": []})

    need(
        type(values) is list
        and len(values) <= 8
        and all(
            type(value) is int and -(1 << 63) <= value < (1 << 63) for value in values
        )
    )
    vector = expr(
        vector,
        "vec_constructor",
        VECTOR,
        "own",
        {"element", "count", "statements", "tail"},
    )
    need(
        vector["element"] == {"kind": "primitive", "name": "i64"}
        and type(vector["count"]) is int
        and vector["count"] == len(values)
        and type(vector["statements"]) is list
        and len(vector["statements"]) == len(values) + 1
    )
    previous, seen, number = None, set(), 0
    for index, statement in enumerate(vector["statements"]):
        need(
            type(statement) is dict
            and set(statement) == {"kind", "binding", "value"}
            and statement["kind"] == "let"
            and type(statement["binding"]) is dict
        )
        binding = statement["binding"]
        need(
            set(binding) == {"id", "name", "type_id", "ownership_mode"}
            and type(binding["id"]) is str
            and binding["id"]
            and binding["id"] not in seen
            and binding["type_id"] == VECTOR
            and binding["ownership_mode"] == "own"
            and type(binding["name"]) is str
            and binding["name"].startswith("_if")
        )
        digits = binding["name"][3:]
        need(
            digits.isascii()
            and digits.isdigit()
            and not digits.startswith("0")
            and int(digits) > number
        )
        number = int(digits)
        seen.add(binding["id"])
        call = expr(statement["value"], "call", VECTOR, "own", {"callee", "args"})
        need(type(call["args"]) is list)
        if index == 0:
            need(call["callee"] == "core.vec.with-capacity" and len(call["args"]) == 1)
            count = expr(call["args"][0], "usize", "usize", "value", {"value"})
            need(count["value"] == str(len(values)))
        else:
            need(call["callee"] == "core.vec.push" and len(call["args"]) == 2)
            place(call["args"][0], previous)
            integer(call["args"][1], values[index - 1])
        previous = binding["id"]
    place(vector["tail"], previous)


def check_text_vector(expr, values):
    """Match the exact push chain, including order, capacity and UTF-8 bytes."""

    def check(value, kind, ty, ownership, keys):
        require(
            type(value) is dict
            and set(value) == {"kind", "id", "type_id", "ownership_mode", *keys}
            and type(value["id"]) is str
            and value["id"]
            and value["kind"] == kind
            and value["type_id"] == ty
            and value["ownership_mode"] == ownership,
            "invalid text vector expression",
        )

    def arguments(call, callee, count):
        check(call, "call", TEXT_VECTOR, "own", {"callee", "args"})
        require(
            call["callee"] == callee
            and type(call["args"]) is list
            and len(call["args"]) == count,
            "invalid text vector constructor",
        )
        return call["args"]

    for word in reversed(values):
        expr, literal = arguments(expr, "core.vec.push", 2)
        check(literal, "string", "string", "own", {"value", "display"})
        require(
            literal["value"] == word and type(literal["display"]) is str,
            "wrong text vector element",
        )
    (size,) = arguments(expr, "core.vec.with-capacity", 1)
    check(size, "usize", "usize", "value", {"value"})
    require(size["value"] == str(len(values)), "wrong text vector capacity")


def replay(
    compiler,
    binary,
    data,
    nodes,
    target,
    values,
    failure,
    events,
    lookup=None,
    *,
    text=False,
):
    require(regression.file_digest(compiler) == binary, "compiler changed")
    name = target["name"]
    require(name.isascii() and name.isidentifier(), "unsupported list target name")
    require(
        type(values) is list and len(values) <= (MAX_TEXTS if text else 8),
        "invalid list argument",
    )
    vector_type = TEXT_VECTOR if text else VECTOR
    if text:
        from map_replay import _text

        require(
            lookup is None and target["return_type_id"] == "bool",
            "invalid text list replay",
        )
        # A vec_of literal renumbers compiler-generated temporaries in
        # existential helpers. Explicit pushes preserve the original graph.
        literal = f"vec_with_capacity<string>({len(values)}usize)"
        for word in values:
            literal = f"vec_push<string>({literal}, {_text(word)})"
    else:
        require(
            all(type(x) is int and -(1 << 63) <= x < (1 << 63) for x in values),
            "invalid list argument",
        )
        literal = "[" + ", ".join(map(str, values)) + "]"
    if lookup is not None:
        index, fallback = lookup
        require(
            type(index) is int
            and 0 <= index < 1 << 64
            and type(fallback) is int
            and -(1 << 63) <= fallback < 1 << 63,
            "invalid list lookup inputs",
        )
        literal += f", {index}usize, {fallback}"
    suffix = review.digest(data + literal.encode())[7:23]
    selector = "proof.list.replay." + suffix
    setup = f"let replayNames = {literal}; " if text else ""
    argument = "replayNames" if text else literal
    wrapper = (
        data
        + f'\n@id("{selector}") fn spxListReplay{suffix}() -> i64 {{ {setup}let ignored = {name}({argument}); 0 }}\n'.encode()
    )
    if len(wrapper) > review.MAX_SOURCE:
        raise ReplayBudget("wrapper too large")
    try:
        wire, found = review.compile_snapshot(
            compiler, wrapper, expected_compiler=binary
        )
    except ValueError as error:
        if str(error) != "graph exceeds limit":
            raise
        raise ReplayBudget(str(error)) from error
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
    statements = indexed[selector]["body"]["statements"]
    if text:
        require(len(statements) == 2, "invalid text list argument binding")
        binding = statements[0]
        call = statements[1]["value"]
        check_text_vector(binding["value"], values)
    else:
        block = statements[0]["value"]
        require(
            block["kind"] == "block" and len(block["statements"]) == 1,
            "invalid list argument binding",
        )
        binding = block["statements"][0]
        call = block["tail"]
        check_vector(binding["value"], values)
    require(
        binding["kind"] == "let"
        and binding["binding"]["type_id"] == vector_type
        and binding["binding"]["ownership_mode"] == "own"
        and call["kind"] == "call"
        and call["args"][0]["place"]
        == dict(root=binding["binding"]["id"], projections=[])
        and call["callee"] == target["id"]
        and len(call["args"]) == (3 if lookup is not None else 1)
        and call["args"][0]["type_id"] == target["params"][0]["type_id"] == vector_type
        and call["args"][0]["kind"] == "place"
        and call["args"][0]["ownership_mode"] == "own",
        "invalid list wrapper call",
    )
    if lookup is not None:
        position, default = call["args"][1:]
        require(
            position["kind"] == "usize"
            and position["type_id"] == "usize"
            and position["ownership_mode"] == "value"
            and position["value"] == str(index),
            "wrong list lookup index",
        )
        integer(default, fallback)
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
    outcome = dict(kind="failed", status=failure["status"])
    require(
        value["schema"] == "semaprax.contract-trace.v1"
        and value["function"] == selector
        and value["source"]
        == regression.framed(b"semaprax.interpret.source.v1", wrapper)
        and value["revision"] == graph["revision"],
        "wrong list contract trace",
    )
    if exhausted(value, events, outcome):
        raise ReplayBudget("list replay exhausted")
    require(
        value["dropped"] == 0
        and review.encode(value["events"]) == review.encode(events)
        and review.encode(value["outcome"]) == review.encode(outcome),
        "wrong list contract trace",
    )
    return dict(
        mode="interpreter_trace",
        args=[values, *lookup] if lookup is not None else [values],
        failure=failure,
        clause=failure["clause"],
        status=failure["status"],
        trace=review.digest(raw),
        wrapper=review.digest(wrapper),
    )
