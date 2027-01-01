"""Replay a record witness through a checked private source wrapper."""

from pathlib import Path
import tempfile

import regression
import review

require = regression.require


def replay(
    compiler,
    binary,
    data,
    node,
    argument,
    *,
    phase,
    clause,
    overflow,
    stack,
    events,
    dependencies,
    adapter=None,
    index=None,
    tuple_fields=None,
):
    require(
        isinstance(compiler, Path) and compiler.is_absolute(),
        "absolute compiler required",
    )
    require(regression.file_digest(compiler) == binary, "compiler changed")
    require(
        type(data) is bytes and 0 < len(data) <= review.MAX_SOURCE, "invalid source"
    )
    require(
        type(argument) is str and 0 < len(argument.encode()) <= 4096,
        "invalid record argument",
    )
    import record_results

    owned = tuple_fields is None and record_results.admitted(node["return_type_id"])
    name = node["name"]
    require(
        type(name) is str and name.isascii() and name.isidentifier(),
        "invalid target name",
    )
    require(
        (
            owned or node["return_type_id"] in ("i64", "bool")
            if tuple_fields is None
            else type(tuple_fields) is list and 2 <= len(tuple_fields) <= 4
        )
        and len(node["params"]) == 1,
        "invalid target signature",
    )
    original = None
    if owned or tuple_fields is not None:
        raw, found = review.compile_snapshot(compiler, data)
        require(found == binary, "compiler changed")
        original = review.decode(raw)
    suffix = review.digest(data + argument.encode())[7:23]
    selector = f"proof.record.replay.{suffix}"
    wrapper = (
        data
        + f'\n@id("{selector}") fn spxRecordReplay{suffix}() -> i64 {{ let ignored = {name}({argument}); 0 }}\n'.encode()
    )
    require(len(wrapper) <= review.MAX_SOURCE, "wrapper too large")
    wire, found_binary = review.compile_snapshot(compiler, wrapper)
    require(found_binary == binary, "compiler changed")
    graph = review.decode(wire)
    nodes = graph["nodes"]
    target = [n for n in nodes if n.get("id") == node["id"]]
    helper = [n for n in nodes if n.get("id") == selector]
    require(
        len(target) == len(helper) == 1
        and review.encode(target[0]) == review.encode(node),
        "wrapper changed target",
    )
    indexed = {n["id"]: n for n in nodes}
    require(
        len(indexed) == len(nodes)
        and all(
            review.encode(indexed[n["id"]]) == review.encode(n) for n in dependencies
        ),
        "wrapper changed helper",
    )
    helper = helper[0]
    if owned:
        record_results.check_replay(original, graph, node, helper, selector)
        record_results.check_argument(
            original, node, helper["body"]["statements"][0]["value"], argument
        )
    if tuple_fields is not None:
        _check_tuple_wrapper(
            original, graph, node, helper, selector, argument, tuple_fields
        )
    require(
        helper["params"] == [] and helper["return_type_id"] == "i64", "invalid wrapper"
    )
    calls, pending = [], [helper["body"]]
    while pending:
        item = pending.pop()
        if type(item) is dict:
            if item.get("kind") in ("call", "call_instance"):
                calls.append(item)
            pending.extend(item.values())
        elif type(item) is list:
            pending.extend(item)
    require(
        len(calls) == 1 and calls[0].get("callee") == node["id"], "invalid wrapper call"
    )
    require(
        len(calls[0]["args"]) == 1
        and calls[0]["args"][0]["type_id"] == node["params"][0]["type_id"]
        and calls[0]["args"][0].get("kind")
        in ("construct_record", "int", "int32", "uint8", "unary", "bool", "char"),
        "invalid record literal",
    )
    # Reject executable expressions hidden inside the argument, including
    # arithmetic and arbitrary branches; a witness is data, not code.
    # Load the solver-backed float model only once the installation is selected.
    import tuple_float

    tuple_float.bind_argument(calls[0]["args"][0], argument)
    pending = [calls[0]["args"][0]]
    while pending:
        item = pending.pop()
        if type(item) is dict:
            kind = item.get("kind")
            if kind is not None and item.get("type_id") in tuple_float.KINDS:
                # Only an exact finite, infinite or NaN constructor decodes.
                tuple_float.render(item, item["type_id"])
                continue
            require(
                kind is None
                or kind
                in (
                    "construct_record",
                    "construct_variant",
                    "bool",
                    "char",
                    "int32",
                    "uint8",
                    "usize",
                    "int",
                    "string",
                    "unary",
                ),
                "nonliteral argument",
            )
            if kind == "unary":
                require(
                    item.get("op") == "-"
                    and item.get("value", {}).get("kind") in ("int", "int32"),
                    "nonliteral negative",
                )
            pending.extend(item.values())
        elif type(item) is list:
            pending.extend(item)
    expected = regression.POST
    if phase == "requires":
        expected = dict(regression.POST, status=dict(regression.POST["status"], code=1))
    if adapter is not None:
        require(
            overflow is None
            and adapter
            in (
                ("semaprax.text.v1", 1),
                ("semaprax.text.v1", 2),
                ("semaprax.convert.v1", 1),
            ),
            "unrecognized text status",
        )
        domain, code = adapter
        expected = {
            "kind": "failed",
            "status": {
                "schema": "semaprax.status.v1",
                "domain_id": domain,
                "code": code,
                "class": "adapter",
                "retryable": False,
            },
        }
    if overflow is not None:
        require(overflow in (1, 2, 3), "unrecognized arithmetic status")
        expected = {
            "kind": "failed",
            "status": {
                "schema": "semaprax.status.v1",
                "domain_id": "semaprax.arithmetic.v1",
                "code": overflow,
                "class": "arithmetic",
                "retryable": False,
            },
        }
    with tempfile.TemporaryDirectory(prefix="record-witness-") as directory:
        work = Path(directory)
        probe = work / "probe.spx"
        probe.write_bytes(wrapper)
        first = regression.evaluate(
            compiler, work, wrapper, {"revision": graph["revision"]}, helper, []
        )
        require(
            review.encode(first["outcome"]) == review.encode(expected),
            "witness did not reproduce",
        )
        code, trace = regression.run(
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
            "trace refused or changed",
        )
        value = review.decode(trace, regression.LIMIT)
        require(
            value["schema"] == "semaprax.contract-trace.v1"
            and value["source"]
            == regression.framed(b"semaprax.interpret.source.v1", wrapper)
            and value["revision"] == graph["revision"]
            and value["function"] == selector
            and value["dropped"] == 0
            and review.encode(value["outcome"]) == review.encode(expected),
            "trace binding drift",
        )
        require(
            (phase == "body" or (events and events[-1]["outcome"] != "passed"))
            and review.encode(value["events"]) == review.encode(events),
            "wrong contract trace",
        )
        return dict(
            **({"index": index} if index is not None else {}),
            mode="interpreter_trace",
            function=stack[-1],
            stack=stack,
            phase=phase,
            clause=clause,
            status=first["outcome"]["status"],
            interpreter=first["interpreter"],
            trace=review.digest(trace),
            wrapper=review.digest(wrapper),
        )


def _check_tuple_wrapper(
    original, wrapped, node, helper, selector, argument, tuple_fields
):
    """Authenticate the entire original graph, tuple layout and literal call."""

    def inventory(graph):
        require(
            type(graph) is dict and type(graph.get("nodes")) is list, "invalid graph"
        )
        result = {}
        for item in graph["nodes"]:
            require(
                type(item) is dict
                and type(item.get("id")) is str
                and item["id"]
                and item["id"] not in result,
                "invalid graph identity",
            )
            result[item["id"]] = item
        return result

    old, new = inventory(original), inventory(wrapped)
    require(
        selector not in old
        and set(new) == set(old) | {selector}
        and all(
            review.encode(value) == review.encode(new[key])
            for key, value in old.items()
        )
        and node["id"] in old
        and review.encode(old[node["id"]]) == review.encode(node),
        "wrapper changed original declarations",
    )
    records = [
        item
        for item in old.values()
        if item.get("kind") == "record"
        and item.get("type_id") == node["return_type_id"]
    ]
    require(len(records) == 1, "invalid tuple result record")
    result_record = records[0]
    ids = result_record.get("fields")
    require(
        type(ids) is list
        and 2 <= len(ids) <= 4
        and len(set(ids)) == len(ids)
        and len(tuple_fields) == len(ids),
        "invalid tuple fields",
    )
    for index, (identity, field) in enumerate(zip(ids, tuple_fields, strict=True)):
        require(
            type(identity) is str
            and identity in old
            and type(field) is dict
            and review.encode(field) == review.encode(old[identity])
            and field.get("kind") == "field"
            and field.get("owner") == result_record["id"]
            and type(field.get("index")) is int
            and field["index"] == index
            and field.get("type_id")
            in ("i64", "bool", "char", "i32", "u8", "usize", "f32", "f64")
            and field.get("name") == ("first", "second", "third", "fourth")[index],
            "invalid tuple result layout",
        )
    require(
        result_record.get("persistent") is True
        and result_record.get("identity_origin") == "explicit"
        and not result_record.get("invariants"),
        "invalid tuple record",
    )
    require(
        helper.get("kind") == "function"
        and helper.get("id") == selector
        and helper.get("identity_origin") == "explicit"
        and helper.get("persistent") is True
        and helper.get("params") == []
        and helper.get("return_type_id") == "i64"
        and helper.get("effects") == []
        and helper.get("requires_graph") == []
        and helper.get("ensures_graph") == [],
        "invalid wrapper signature",
    )
    body = helper.get("body")
    require(
        type(body) is dict
        and body.get("kind") == "block"
        and body.get("type_id") == "i64"
        and body.get("ownership_mode") == "value"
        and type(body.get("statements")) is list
        and len(body["statements"]) == 1,
        "invalid wrapper body",
    )
    tail = body.get("tail")
    require(
        type(tail) is dict
        and tail.get("kind") == "int"
        and tail.get("type_id") == "i64"
        and tail.get("ownership_mode") == "value"
        and tail.get("value") == "0",
        "invalid wrapper tail",
    )
    statement = body["statements"][0]
    require(
        type(statement) is dict
        and set(statement) == {"kind", "binding", "value"}
        and statement["kind"] == "let"
        and type(statement["binding"]) is dict
        and statement["binding"].get("name") == "ignored"
        and statement["binding"].get("type_id") == node["return_type_id"]
        and statement["binding"].get("ownership_mode") == "value",
        "invalid wrapper binding",
    )
    call = statement["value"]
    require(
        type(call) is dict
        and call.get("kind") == "call"
        and call.get("callee") == node["id"]
        and call.get("type_id") == node["return_type_id"]
        and call.get("ownership_mode") == "value"
        and type(call.get("args")) is list
        and len(call["args"]) == 1,
        "invalid wrapper call",
    )
    param = node["params"][0]
    require(
        type(param) is dict and param.get("ownership_mode") == "value",
        "invalid tuple input",
    )

    def literal(value, ty):
        require(
            type(value) is dict
            and value.get("type_id") == ty
            and value.get("ownership_mode") == "value",
            "invalid literal type",
        )
        if ty == "bool":
            require(
                value.get("kind") == "bool" and type(value.get("value")) is bool,
                "invalid boolean literal",
            )
            return "true" if value["value"] else "false"
        if ty in ("f32", "f64"):
            import tuple_float

            return tuple_float.render(value, ty)
        if ty == "char":
            import record_contracts

            require(
                value.get("kind") == "char" and type(value.get("value")) is int,
                "invalid character literal",
            )
            return record_contracts.char_literal(value["value"])
        if ty == "usize":
            import record_contracts

            raw = value.get("value")
            require(
                value.get("kind") == "usize"
                and type(raw) is str
                and raw.isascii()
                and raw.isdecimal()
                and str(int(raw)) == raw,
                "invalid usize literal",
            )
            return record_contracts.width_literal(ty, int(raw))
        if ty in ("i32", "u8"):
            import record_contracts

            kind = "int32" if ty == "i32" else "uint8"
            sign = 1
            if value.get("kind") == "unary":
                require(ty == "i32" and value.get("op") == "-", "invalid sign")
                value, sign = value.get("value"), -1
            require(
                type(value) is dict
                and value.get("kind") == kind
                and value.get("type_id") == ty
                and value.get("ownership_mode") == "value"
                and type(value.get("value")) is int,
                "invalid width literal",
            )
            return record_contracts.width_literal(ty, sign * value["value"])
        require(ty == "i64", "unsupported literal type")
        if value.get("kind") == "unary":
            require(value.get("op") == "-", "invalid negative literal")
            inner = value.get("value")
            require(
                type(inner) is dict and inner.get("kind") == "int",
                "invalid negative literal",
            )
            text = "-" + str(inner.get("value"))
        else:
            require(
                value.get("kind") == "int" and type(value.get("value")) is str,
                "invalid integer literal",
            )
            text = value["value"]
        try:
            number = int(text)
        except ValueError as error:
            raise ValueError("invalid integer literal") from error
        require(
            str(number) == text and -(1 << 63) <= number < (1 << 63),
            "invalid integer literal",
        )
        return text

    value = call["args"][0]
    if param["type_id"] in ("i64", "bool"):
        text = literal(value, param["type_id"])
    else:
        records = [
            item
            for item in old.values()
            if item.get("kind") == "record" and item.get("type_id") == param["type_id"]
        ]
        require(
            len(records) == 1
            and type(value) is dict
            and value.get("kind") == "construct_record"
            and value.get("record") == records[0]["id"]
            and value.get("type_id") == param["type_id"]
            and value.get("ownership_mode") == "value",
            "invalid record argument",
        )
        record = records[0]
        fields = record.get("fields")
        initializers = value.get("fields")
        require(
            record.get("identity_origin") == "explicit"
            and record.get("persistent") is True
            and not record.get("invariants")
            and type(record.get("name")) is str
            and record["name"].isascii()
            and record["name"].isidentifier()
            and type(fields) is list
            and 1 <= len(fields) <= 8
            and len(set(fields)) == len(fields)
            and type(initializers) is list
            and len(initializers) == len(fields),
            "invalid record argument layout",
        )
        parts = []
        for index, (identity, init) in enumerate(
            zip(fields, initializers, strict=True)
        ):
            require(
                identity in old
                and type(init) is dict
                and set(init) == {"field", "value"}
                and init["field"] == identity,
                "invalid argument field",
            )
            field = old[identity]
            require(
                field.get("kind") == "field"
                and field.get("owner") == record["id"]
                and type(field.get("index")) is int
                and field["index"] == index
                and field.get("type_id")
                in ("i64", "bool", "char", "i32", "u8", "usize", "f32", "f64")
                and type(field.get("name")) is str
                and field["name"].isascii()
                and field["name"].isidentifier(),
                "invalid argument field layout",
            )
            parts.append(
                field["name"] + ": " + literal(init["value"], field["type_id"])
            )
        text = record["name"] + " { " + ", ".join(parts) + " }"
    require(argument == text, "wrapper argument differs")
