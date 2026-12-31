"""Run one concrete flat-record proof exercise through a checked wrapper."""

from pathlib import Path
import tempfile

import regression
import review

require = regression.require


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
    require(
        type(graph) is dict
        and type(graph.get("nodes")) is list
        and type(node) is dict
        and node.get("kind") == "function"
        and node.get("identity_origin") == "explicit"
        and node.get("persistent") is True
        and node.get("effects") == []
        and node.get("return_type_id") in ("i64", "bool")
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
        and type(case["expected"]) is str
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
        type(param) is dict and param.get("ownership_mode") == "value",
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
            and type(field["value"]) is str
            and field_id in indexed,
            "invalid field witness",
        )
        decl = indexed[field_id]
        require(
            decl.get("kind") == "field"
            and decl.get("owner") == record["id"]
            and decl.get("index") == i
            and decl.get("type_id") in ("i64", "bool")
            and type(decl.get("name")) is str
            and decl["name"].isascii()
            and decl["name"].isidentifier(),
            "invalid field declaration",
        )
        text = field["value"]
        if decl["type_id"] == "bool":
            require(text in ("true", "false"), "invalid boolean field")
        else:
            try:
                value = int(text)
            except ValueError as error:
                raise ValueError("invalid integer field") from error
            require(
                str(value) == text and -(1 << 63) <= value < (1 << 63),
                "invalid integer field",
            )
        rows.append((decl, text))
    require(len(set(record["fields"])) == len(rows), "duplicate field identity")
    literal = (
        record_name
        + " { "
        + ", ".join(f"{decl['name']}: {value}" for decl, value in rows)
        + " }"
    )
    require(
        case["args"][0] == literal and len(literal.encode()) <= 4096,
        "record literal differs from fields",
    )
    expected = case["expected"]
    if node["return_type_id"] == "bool":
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
    wrapper_suffix = f'\n@id("{selector}") fn spxRecordExercise{suffix_id}() -> {node["return_type_id"]} {{ {name}({literal}) }}\n'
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
        and helper.get("return_type_id") == node["return_type_id"]
        and helper.get("effects") == []
        and helper.get("requires_graph") == []
        and helper.get("ensures_graph") == [],
        "invalid wrapper signature",
    )
    body = helper["body"]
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
        value = field["value"]
        if decl["type_id"] == "bool":
            require(
                value.get("kind") == "bool"
                and type(value.get("value")) is bool
                and value["value"] == (text == "true"),
                "wrapper boolean differs",
            )
        else:
            if value.get("kind") == "unary" and value.get("op") == "-":
                inner = value.get("value")
                require(
                    type(inner) is dict and inner.get("kind") == "int",
                    "invalid negative field",
                )
                actual = "-" + str(inner.get("value"))
            else:
                require(value.get("kind") == "int", "invalid integer field")
                actual = value.get("value")
            require(actual == text, "wrapper integer differs")
    with tempfile.TemporaryDirectory(prefix="record-exercise-", dir=work) as directory:
        root = Path(directory)
        (root / "probe.spx").write_bytes(wrapper)
        result = regression.evaluate(
            compiler, root, wrapper, {"revision": compiled["revision"]}, helper, []
        )
    require(regression.file_digest(compiler) == binary, "compiler changed")
    return dict(
        outcome=result["outcome"],
        interpreter=result["interpreter"],
        wrapper=review.digest(wrapper),
        wrapper_suffix=wrapper_suffix,
        selector=selector,
    )
