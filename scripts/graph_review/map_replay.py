"""Replay a map-model counterexample through the checked interpreter."""

from pathlib import Path
import tempfile

import regression
import review
from regression import require

from map_terms import MAP as _MAP, TEXT_MAP as _STRING_MAP


def _integer(value):
    require(type(value) is int and -(1 << 63) <= value < (1 << 63), "invalid i64")
    return str(value)


def _text(value):
    require(type(value) is str, "invalid string")
    try:
        encoded = value.encode("utf-8")
    except UnicodeEncodeError as error:
        raise ValueError("invalid UTF-8 string") from error
    require(len(encoded) <= 256, "string witness too long")
    return (
        '"'
        + "".join(
            c if c.isprintable() and c not in ('"', "\\") else f"\\u{{{ord(c):x}}}"
            for c in value
        )
        + '"'
    )


def _source(value, ty):
    return _text(value) if ty == "string" else _integer(value)


def _literal(expr, value):
    if type(value) is str:
        _text(value)
        require(
            type(expr) is dict
            and expr.get("type_id") == "string"
            and expr.get("ownership_mode") == "own"
            and expr.get("kind") == "string"
            and expr.get("value") == value,
            "string argument changed",
        )
        return
    require(
        type(expr) is dict
        and expr.get("type_id") == "i64"
        and expr.get("ownership_mode") == "value",
        "invalid scalar argument",
    )
    text = _integer(value)
    if expr.get("kind") == "unary":
        require(expr.get("op") == "-" and text.startswith("-"), "invalid sign")
        expr = expr["value"]
        text = text[1:]
    require(
        expr.get("kind") == "int" and expr.get("value") == text,
        "scalar argument changed",
    )


def replay(compiler, binary, data, nodes, target, pairs, arguments, phase, index):
    require(
        isinstance(compiler, Path)
        and compiler.is_absolute()
        and type(data) is bytes
        and len(data) <= review.MAX_SOURCE
        and type(nodes) is dict
        and type(target) is str
        and target in nodes,
        "invalid map replay input",
    )
    require(regression.file_digest(compiler) == binary, "compiler changed")
    node = nodes[target]
    name = node["name"]
    require(
        node["kind"] == "function"
        and node["persistent"] is True
        and node["identity_origin"] == "explicit"
        and node["effects"] == []
        and name.isascii()
        and name.isidentifier()
        and phase == "ensures"
        and type(index) is int
        and 0 <= index < len(node["ensures_graph"]),
        "invalid replay target",
    )
    require(type(arguments) is list and len(arguments) <= 8, "invalid arguments")
    if pairs is not None:
        require(
            type(pairs) is list
            and len(pairs) <= 4
            and all(type(pair) is list and len(pair) == 2 for pair in pairs),
            "invalid map witness",
        )
    params = node["params"]
    require(len(params) == len(arguments) + (pairs is not None), "wrong argument count")
    if pairs is not None:
        require(
            params[0]["type_id"] in (_MAP, _STRING_MAP)
            and params[0]["ownership_mode"] == "borrow",
            "unsupported map parameter",
        )
    require(
        all(
            (p["type_id"], p["ownership_mode"]) in (("i64", "value"), ("string", "own"))
            for p in params[(pairs is not None) :]
        ),
        "unsupported scalar parameter",
    )
    args = [
        _source(value, param["type_id"])
        for value, param in zip(arguments, params[(pairs is not None) :], strict=True)
    ]
    setup = ""
    if pairs is not None:
        key_type = "string" if params[0]["type_id"] == _STRING_MAP else "i64"
        for key, value in pairs:
            _source(key, key_type)
            _integer(value)
        keys = [
            key.encode("utf-8") if key_type == "string" else key for key, _ in pairs
        ]
        require(
            all(keys[i] < keys[i + 1] for i in range(len(keys) - 1)),
            "map keys are not sorted and distinct",
        )
        if key_type == "string":
            setup = f"let mut spxMap = map_new({len(pairs)}usize); "
            setup += "".join(
                f"spxMap = map_set(spxMap, {_text(k)}, {_integer(v)}); "
                for k, v in pairs
            )
        else:
            setup = f"let mut spxMap = map_new<i64, i64>({len(pairs)}usize); "
            setup += "".join(
                f"spxMap.insert({_integer(k)}, {_integer(v)}); " for k, v in pairs
            )
        args.insert(0, "spxMap")
    identity = review.digest(
        data + review.encode([target, pairs, arguments, phase, index])
    )[7:23]
    selector = "proof.map.replay." + identity
    suffix = (
        f'\n@id("{selector}") fn spxMapReplay{identity}() -> i64 '
        f"{{ {setup}let spxIgnored = {name}({', '.join(args)}); 0 }}\n"
    )
    wrapper = data + suffix.encode()
    require(len(wrapper) <= review.MAX_SOURCE, "wrapper too large")
    raw, found = review.compile_snapshot(compiler, wrapper, expected_compiler=binary)
    graph = review.decode(raw)
    indexed = {n["id"]: n for n in graph["nodes"]}
    require(
        found == binary
        and selector not in nodes
        and len(indexed) == len(graph["nodes"]),
        "invalid wrapper graph",
    )
    empty = dict(
        kind="loan_plan",
        schema="semaprax.loan-plan.v1",
        loans=[],
        endpoints=[],
        edges=[],
    )
    for key, original in nodes.items():
        current = dict(indexed.get(key, {}))
        if "loans" not in original and current.get("loans") == empty:
            del current["loans"]
        require(
            review.encode(current) == review.encode(original),
            "wrapper changed proof input",
        )
    helper = indexed[selector]
    body = helper["body"]
    require(
        helper["kind"] == "function"
        and helper["params"] == []
        and helper["return_type_id"] == "i64"
        and helper["effects"] == []
        and helper["requires_graph"] == []
        and helper["ensures_graph"] == []
        and body["kind"] == "block"
        and len(body["statements"]) == 1 + (0 if pairs is None else 1 + len(pairs)),
        "invalid map wrapper",
    )
    statements = body["statements"]
    if pairs is not None:
        first = statements[0]
        init = first["value"]
        require(
            first["kind"] == "let"
            and first.get("mutable") is True
            and first["binding"]["type_id"] == params[0]["type_id"]
            and init["kind"] == "call"
            and init["callee"]
            == (
                "core.map.new" if key_type == "string" else "core.collection.map.new.v2"
            )
            and len(init["args"]) == 1
            and init["args"][0]["kind"] == "usize"
            and init["args"][0]["value"] == str(len(pairs)),
            "invalid map allocation",
        )
        root = first["binding"]["id"]
        for statement, (key, value) in zip(statements[1:-1], pairs, strict=True):
            call = statement["value"]
            require(
                statement["kind"] == "assign"
                and statement["target"]["id"] == root
                and call["kind"] == "call"
                and call["callee"]
                == (
                    "core.map.set"
                    if key_type == "string"
                    else "core.collection.map.set.v2"
                )
                and len(call["args"]) == 3
                and call["args"][0]["kind"] == "place"
                and call["args"][0]["type_id"] == params[0]["type_id"]
                and call["args"][0]["ownership_mode"] == "own"
                and call["args"][0]["place"] == dict(root=root, projections=[]),
                "invalid map insertion",
            )
            _literal(call["args"][1], key)
            _literal(call["args"][2], value)
    last = statements[-1]
    call = last["value"]
    require(
        last["kind"] == "let"
        and call["kind"] == "call"
        and call["callee"] == target
        and len(call["args"]) == len(params),
        "wrong target call",
    )
    if pairs is not None:
        require(
            call["args"][0]["kind"] == "place"
            and call["args"][0]["type_id"] == params[0]["type_id"]
            and call["args"][0]["place"] == dict(root=root, projections=[]),
            "wrong map argument",
        )
    for expr, value in zip(call["args"][(pairs is not None) :], arguments, strict=True):
        _literal(expr, value)
    _literal(body["tail"], 0)
    strings = any(p["type_id"] == "string" for p in params)
    schema = (
        "semaprax.contract-trace.internal-strings.v1"
        if strings
        else "semaprax.contract-trace.v1"
    )
    with tempfile.TemporaryDirectory(prefix="map-witness-") as directory:
        work = Path(directory)
        probe = work / "probe.spx"
        probe.write_bytes(wrapper)
        code, wire = regression.run(
            work,
            [
                compiler,
                "interpret-strings" if strings else "interpret",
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
            "map replay refused or changed",
        )
    trace = review.decode(wire, regression.LIMIT)
    require(
        type(trace) is dict
        and set(trace)
        == {"schema", "source", "revision", "function", "dropped", "events", "outcome"}
        and trace["schema"] == schema
        and trace["function"] == selector
        and trace["revision"] == graph["revision"]
        and type(trace["dropped"]) is int
        and trace["dropped"] == 0
        and trace["source"]
        == regression.framed(b"semaprax.interpret.source.v1", wrapper)
        and review.encode(trace["outcome"]) == review.encode(regression.POST),
        "invalid map trace",
    )
    clause = node["ensures_graph"][index]["id"]
    events = [
        dict(function=target, phase="requires", clause=c["id"], outcome="passed")
        for c in node["requires_graph"]
    ] + [
        dict(
            function=target,
            phase="ensures",
            clause=c["id"],
            outcome="passed" if i < index else "failed",
        )
        for i, c in enumerate(node["ensures_graph"][: index + 1])
    ]
    require(
        review.encode(trace["events"]) == review.encode(events),
        "wrong map contract trace",
    )
    return dict(
        mode="interpreter_trace",
        failure=dict(phase=phase, index=index, clause=clause),
        args=([pairs] if pairs is not None else []) + arguments,
        clause=clause,
        status=trace["outcome"]["status"],
        trace=review.digest(wire),
        wrapper=review.digest(wrapper),
    )
