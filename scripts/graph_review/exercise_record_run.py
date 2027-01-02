"""Run one concrete flat-record proof exercise through a checked wrapper."""

from pathlib import Path
import tempfile

from record_contracts import MAX_TEXT, OPTION
import exercise_record_result
import record_results
import regression
import review

require = regression.require


def _literal(ty, value):
    """Render only checked data. The graph below must decode to these exact values."""
    if ty in OPTION:
        require(type(value) is dict, "invalid option witness")
        if value == {"case": "core.option.none"}:
            return "None"
        require(
            set(value) == {"case", "value"} and value["case"] == "core.option.some",
            "invalid some witness",
        )
        return "Some(" + _literal(OPTION[ty], value["value"]) + ")"
    if ty == "string":
        require(
            type(value) is dict
            and set(value) == {"text"}
            and type(value["text"]) is str
            and len(value["text"].encode()) <= MAX_TEXT,
            "invalid text witness",
        )
        return (
            '"'
            + "".join(
                c if c.isprintable() and c not in ('"', "\\") else f"\\u{{{ord(c):x}}}"
                for c in value["text"]
            )
            + '"'
        )
    require(type(value) is str and len(value) <= 20, "invalid scalar field")
    if ty == "bool":
        require(value in ("true", "false"), "invalid boolean field")
    else:
        require(
            ty == "i64"
            and str(int(value)) == value
            and -(1 << 63) <= int(value) < (1 << 63),
            "invalid integer field",
        )
    return value


def _check_field(expr, ty, value):
    kind = OPTION.get(ty, ty)
    require(
        type(expr) is dict
        and expr["type_id"] == ty
        and expr["ownership_mode"] == ("own" if kind == "string" else "value"),
        "field type or ownership differs",
    )
    if ty in OPTION:
        require(
            expr["kind"] == "construct_variant"
            and expr["variant"] == "core.option"
            and expr["case"] == value["case"]
            and type(expr["fields"]) is list,
            "option constructor differs",
        )
        if value["case"] == "core.option.none":
            require(expr["fields"] == [], "unexpected None payload")
        else:
            (field,) = expr["fields"]
            require(field["field"] == "core.option.some.value", "wrong Some field")
            _check_field(field["value"], kind, value["value"])
    elif ty == "string":
        require(
            expr["kind"] == "string" and expr["value"] == value["text"],
            "wrapper text differs",
        )
    elif ty == "bool":
        require(
            expr["kind"] == "bool" and expr["value"] is (value == "true"),
            "wrapper boolean differs",
        )
    else:
        if expr["kind"] == "unary":
            require(expr["op"] == "-" and value.startswith("-"), "wrong integer sign")
            expr, value = expr["value"], value[1:]
        require(
            expr["kind"] == "int"
            and expr["type_id"] == "i64"
            and expr["ownership_mode"] == "value"
            and expr["value"] == value,
            "wrapper integer differs",
        )


def run(compiler, work, data, binary, graph, node, case):
    require(
        isinstance(compiler, Path)
        and compiler.is_absolute()
        and isinstance(work, Path)
        and work.is_absolute()
        and work.is_dir(),
        "absolute compiler and scratch required",
    )
    require(
        type(data) is bytes and 0 < len(data) <= review.MAX_SOURCE,
        "invalid record source",
    )
    require(regression.file_digest(compiler) == binary, "compiler changed")
    result_type = node.get("return_type_id") if type(node) is dict else None
    structured = type(result_type) is str and record_results.admitted(result_type)
    require(
        type(graph) is dict
        and type(graph.get("nodes")) is list
        and type(node) is dict
        and node.get("kind") == "function"
        and node.get("identity_origin") == "explicit"
        and node.get("persistent") is True
        and node.get("effects") == []
        and (structured or result_type in ("i64", "bool"))
        and type(node.get("params")) is list
        and len(node["params"]) == 1,
        "unsupported record exercise function",
    )
    require(
        type(case) is dict
        and set(case) == {"args", "expected", "origin", "fields"}
        and type(case["args"]) is list
        and len(case["args"]) == 1
        and type(case["args"][0]) is str
        and type(case["expected"]) is (dict if structured else str)
        and type(case["origin"]) is str
        and bool(case["origin"])
        and type(case["fields"]) is list,
        "invalid record exercise case",
    )
    name = node.get("name")
    require(
        type(name) is str and name.isascii() and name.isidentifier(),
        "invalid target name",
    )
    original = graph["nodes"]
    indexed = {}
    for item in original:
        require(
            type(item) is dict
            and type(item.get("id")) is str
            and item["id"]
            and item["id"] not in indexed,
            "invalid graph identity",
        )
        indexed[item["id"]] = item
    require(
        node.get("id") in indexed
        and review.encode(indexed[node["id"]]) == review.encode(node),
        "target differs from graph",
    )
    param = node["params"][0]
    require(
        type(param) is dict and param.get("ownership_mode") in ("value", "own"),
        "invalid record parameter",
    )
    records = [
        item
        for item in original
        if item.get("kind") == "record" and item.get("type_id") == param.get("type_id")
    ]
    require(len(records) == 1, "invalid record identity")
    record = records[0]
    require(
        record.get("identity_origin") == "explicit"
        and record.get("persistent") is True
        and not record.get("invariants")
        and type(record.get("fields")) is list
        and 1 <= len(record["fields"]) <= 8,
        "unsupported record",
    )
    record_name = record.get("name")
    require(
        type(record_name) is str
        and record_name.isascii()
        and record_name.isidentifier(),
        "invalid record name",
    )
    require(len(case["fields"]) == len(record["fields"]), "invalid record field count")
    rows = []
    for i, (field_id, field) in enumerate(
        zip(record["fields"], case["fields"], strict=True)
    ):
        require(
            type(field) is dict
            and set(field) == {"id", "value"}
            and field["id"] == field_id
            and field_id in indexed,
            "invalid field witness",
        )
        decl = indexed[field_id]
        require(
            decl.get("kind") == "field"
            and decl.get("owner") == record["id"]
            and decl.get("index") == i
            and decl.get("type_id") in ("i64", "bool", "string", *OPTION)
            and type(decl.get("name")) is str
            and decl["name"].isascii()
            and decl["name"].isidentifier(),
            "invalid field declaration",
        )
        rows.append((decl, field["value"]))
    owned = any(
        OPTION.get(decl["type_id"], decl["type_id"]) == "string" for decl, _ in rows
    )
    require(
        param["ownership_mode"] == ("own" if owned else "value"),
        "wrong record ownership",
    )
    require(len(set(record["fields"])) == len(rows), "duplicate field identity")
    literal = (
        record_name
        + " { "
        + ", ".join(
            f"{decl['name']}: {_literal(decl['type_id'], value)}"
            for decl, value in rows
        )
        + " }"
    )
    require(
        case["args"][0] == literal and len(literal.encode()) <= 4096,
        "record literal differs from fields",
    )
    expected = case["expected"]
    if structured:
        # Validate the bounded shape before using any of it in source.
        _literal(result_type, expected)
    elif node["return_type_id"] == "bool":
        require(expected in ("true", "false"), "invalid expected boolean")
    else:
        try:
            number = int(expected)
        except ValueError as error:
            raise ValueError("invalid expected integer") from error
        require(
            str(number) == expected and -(1 << 63) <= number < (1 << 63),
            "invalid expected integer",
        )
    suffix_id = review.digest(data + literal.encode())[7:23]
    selector = f"proof.record.exercise.{suffix_id}"
    invocation, wrapper_type = f"{name}({literal})", result_type
    if structured:
        wrapper_type = "i64"
        invocation = exercise_record_result.body(
            result_type, invocation, expected, _literal
        )
    wrapper_suffix = f'\n@id("{selector}") fn spxRecordExercise{suffix_id}() -> {wrapper_type} {{ {invocation} }}\n'
    wrapper = data + wrapper_suffix.encode()
    require(
        len(wrapper) <= review.MAX_SOURCE and selector not in indexed, "invalid wrapper"
    )
    raw, found = review.compile_snapshot(compiler, wrapper)
    require(found == binary, "compiler changed")
    compiled = review.decode(raw)
    wrapped = {}
    for item in compiled["nodes"]:
        require(
            type(item) is dict
            and type(item.get("id")) is str
            and item["id"]
            and item["id"] not in wrapped,
            "invalid wrapper graph",
        )
        wrapped[item["id"]] = item
    require(
        all(
            key in wrapped and review.encode(value) == review.encode(wrapped[key])
            for key, value in indexed.items()
        ),
        "wrapper changed original declarations",
    )
    require(set(wrapped) == set(indexed) | {selector}, "wrapper changed inventory")
    helper = wrapped[selector]
    require(
        helper.get("kind") == "function"
        and helper.get("identity_origin") == "explicit"
        and helper.get("persistent") is True
        and helper.get("params") == []
        and helper.get("return_type_id") == wrapper_type
        and helper.get("effects") == []
        and helper.get("requires_graph") == []
        and helper.get("ensures_graph") == [],
        "invalid wrapper signature",
    )
    body = helper["body"]
    if structured:
        call = exercise_record_result.checked_call(body, node, expected)
    else:
        require(
            body.get("kind") == "block" and body.get("statements") == [],
            "invalid wrapper body",
        )
        call = body.get("tail")
    require(
        type(call) is dict
        and call.get("kind") == "call"
        and call.get("callee") == node["id"]
        and call.get("type_id") == node["return_type_id"]
        and type(call.get("args")) is list
        and len(call["args"]) == 1,
        "invalid wrapper call",
    )
    argument = call["args"][0]
    require(
        type(argument) is dict
        and argument.get("kind") == "construct_record"
        and argument.get("record") == record["id"]
        and argument.get("ownership_mode") == param["ownership_mode"]
        and argument.get("type_id") == record["type_id"]
        and type(argument.get("fields")) is list
        and len(argument["fields"]) == len(rows),
        "invalid wrapper record",
    )
    for field, (decl, text) in zip(argument["fields"], rows, strict=True):
        require(
            type(field) is dict
            and field.get("field") == decl["id"]
            and type(field.get("value")) is dict,
            "wrapper field differs",
        )
        _check_field(field["value"], decl["type_id"], text)
    with tempfile.TemporaryDirectory(prefix="record-exercise-", dir=work) as directory:
        root = Path(directory)
        (root / "probe.spx").write_bytes(wrapper)
        result = regression.evaluate(
            compiler, root, wrapper, {"revision": compiled["revision"]}, helper, []
        )
    require(regression.file_digest(compiler) == binary, "compiler changed")
    return dict(
        **(exercise_record_result.observation(result["outcome"]) if structured else {}),
        outcome=result["outcome"],
        interpreter=result["interpreter"],
        wrapper=review.digest(wrapper),
        wrapper_suffix=wrapper_suffix,
        selector=selector,
    )
