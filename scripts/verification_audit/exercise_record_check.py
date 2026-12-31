"""Independently bind a checked record exercise helper to its receipt case."""

from backends import require, review


OPTIONS = {
    f"nominal:11:core.option:1:{len(kind)}:{kind}": kind
    for kind in ("i64", "bool", "string")
}


def literal_value(ty, witness):
    if ty in OPTIONS:
        require(
            type(witness) is dict
            and witness.get("case") in ("core.option.none", "core.option.some"),
            "invalid option field",
        )
        if witness["case"] == "core.option.none":
            require(set(witness) == {"case"}, "invalid none field")
            return "None"
        require(set(witness) == {"case", "value"}, "invalid some field")
        return "Some(" + literal_value(OPTIONS[ty], witness["value"]) + ")"
    if ty == "string":
        require(
            type(witness) is dict
            and set(witness) == {"text"}
            and type(witness["text"]) is str
            and len(witness["text"].encode("utf-8")) <= 256,
            "invalid text field",
        )
        return (
            '"'
            + "".join(
                c if c.isprintable() and c not in ('"', "\\") else f"\\u{{{ord(c):x}}}"
                for c in witness["text"]
            )
            + '"'
        )
    require(type(witness) is str, "invalid scalar field")
    if ty == "bool":
        require(witness in ("true", "false"), "invalid boolean field")
    else:
        require(ty == "i64" and len(witness) <= 20, "invalid integer field")
        try:
            number = int(witness)
        except ValueError as error:
            raise ValueError("invalid integer field") from error
        require(
            str(number) == witness and -(1 << 63) <= number < (1 << 63),
            "invalid integer field",
        )
    return witness


def check_value(expr, value, ty, witness):
    if ty in OPTIONS:
        inner = OPTIONS[ty]
        ownership = "own" if inner == "string" else "value"
        value = expr(
            value, "construct_variant", ty, ownership, {"variant", "case", "fields"}
        )
        require(
            value["variant"] == "core.option"
            and value["case"] == witness["case"]
            and type(value["fields"]) is list,
            "wrong option value",
        )
        if witness["case"] == "core.option.none":
            require(value["fields"] == [], "unexpected none payload")
        else:
            require(len(value["fields"]) == 1, "invalid some payload")
            field = value["fields"][0]
            require(
                type(field) is dict
                and set(field) == {"field", "value"}
                and field["field"] == "core.option.some.value",
                "wrong some payload",
            )
            check_value(expr, field["value"], inner, witness["value"])
    elif ty == "string":
        value = expr(value, "string", "string", "own", {"value", "display"})
        require(
            value["value"] == witness["text"] and type(value["display"]) is str,
            "wrong text value",
        )
    elif ty == "bool":
        value = expr(value, "bool", "bool", "value", {"value"})
        require(
            type(value["value"]) is bool and value["value"] == (witness == "true"),
            "wrong boolean value",
        )
    else:
        require(type(value) is dict, "invalid integer expression")
        if value.get("kind") == "unary":
            value = expr(value, "unary", "i64", "value", {"op", "value"})
            require(value["op"] == "-", "invalid negative operator")
            value = expr(value["value"], "int", "i64", "value", {"value"})
            actual = "-" + str(value["value"])
        else:
            value = expr(value, "int", "i64", "value", {"value"})
            actual = value["value"]
        require(
            type(value["value"]) is str and actual == witness, "wrong integer value"
        )


def validate(graph, node, helper, case):
    try:
        return _validate(graph, node, helper, case)
    except (KeyError, IndexError, TypeError, AttributeError, UnicodeError) as error:
        raise ValueError("invalid record exercise wrapper") from error


def _validate(graph, node, helper, case):
    require(
        type(graph) is dict
        and type(graph.get("nodes")) is list
        and type(node) is dict
        and type(helper) is dict
        and type(case) is dict,
        "invalid record exercise input",
    )
    nodes = {}
    for item in graph["nodes"]:
        require(
            type(item) is dict
            and type(item.get("id")) is str
            and item["id"]
            and item["id"] not in nodes,
            "invalid graph identity",
        )
        nodes[item["id"]] = item
    require(
        type(node.get("id")) is str
        and node["id"] in nodes
        and review.encode(nodes[node["id"]]) == review.encode(node)
        and node.get("kind") == "function"
        and node.get("persistent") is True
        and node.get("identity_origin") == "explicit"
        and node.get("effects") == []
        and node.get("return_type_id") in ("i64", "bool")
        and type(node.get("params")) is list
        and len(node["params"]) == 1,
        "invalid record target",
    )
    param = node["params"][0]
    require(
        type(param) is dict and param.get("ownership_mode") in ("value", "own"),
        "invalid record parameter",
    )
    records = [
        item
        for item in nodes.values()
        if item.get("kind") == "record" and item.get("type_id") == param.get("type_id")
    ]
    require(len(records) == 1, "invalid record identity")
    record = records[0]
    require(
        record.get("identity_origin") == "explicit"
        and record.get("persistent") is True
        and not record.get("invariants")
        and type(record.get("fields")) is list
        and 1 <= len(record["fields"]) <= 8
        and len(set(record["fields"])) == len(record["fields"]),
        "invalid record",
    )
    require(
        type(record.get("name")) is str
        and record["name"].isascii()
        and record["name"].isidentifier(),
        "invalid record name",
    )
    require(
        type(case.get("args")) is list
        and len(case["args"]) == 1
        and type(case["args"][0]) is str
        and type(case.get("fields")) is list
        and len(case["fields"]) == len(record["fields"]),
        "invalid record case",
    )
    rows = []
    for index, (identity, value) in enumerate(
        zip(record["fields"], case["fields"], strict=True)
    ):
        require(
            type(identity) is str
            and identity in nodes
            and type(value) is dict
            and set(value) == {"id", "value"}
            and value["id"] == identity,
            "invalid record field",
        )
        decl = nodes[identity]
        require(
            decl.get("kind") == "field"
            and decl.get("owner") == record["id"]
            and type(decl.get("index")) is int
            and decl["index"] == index
            and decl.get("type_id") in ("i64", "bool", "string", *OPTIONS)
            and type(decl.get("name")) is str
            and decl["name"].isascii()
            and decl["name"].isidentifier(),
            "invalid field declaration",
        )
        text = literal_value(decl["type_id"], value["value"])
        rows.append((decl, value["value"], text))
    owned = any(OPTIONS.get(d["type_id"], d["type_id"]) == "string" for d, _, _ in rows)
    require(
        param["ownership_mode"] == ("own" if owned else "value"),
        "wrong record ownership",
    )
    literal = (
        record["name"]
        + " { "
        + ", ".join(f"{decl['name']}: {text}" for decl, _, text in rows)
        + " }"
    )
    require(
        case["args"][0] == literal and len(literal.encode()) <= 4096,
        "record literal differs",
    )
    require(
        helper.get("kind") == "function"
        and helper.get("persistent") is True
        and helper.get("identity_origin") == "explicit"
        and helper.get("params") == []
        and helper.get("effects") == []
        and helper.get("requires_graph") == []
        and helper.get("ensures_graph") == []
        and helper.get("return_type_id") == node["return_type_id"]
        and type(helper.get("id")) is str
        and helper["id"] not in nodes,
        "invalid record helper",
    )

    def expr(value, kind, ty, ownership, fields):
        require(
            type(value) is dict
            and set(value) == {"id", "kind", "type_id", "ownership_mode", *fields}
            and type(value["id"]) is str
            and value["id"]
            and value["kind"] == kind
            and value["type_id"] == ty
            and value["ownership_mode"] == ownership,
            "invalid wrapper expression",
        )
        return value

    body = expr(
        helper.get("body"),
        "block",
        node["return_type_id"],
        "value",
        {"statements", "tail"},
    )
    require(body["statements"] == [], "wrapper contains statements")
    call = expr(
        body["tail"], "call", node["return_type_id"], "value", {"callee", "args"}
    )
    require(
        call["callee"] == node["id"]
        and type(call["args"]) is list
        and len(call["args"]) == 1,
        "invalid wrapper call",
    )
    argument = expr(
        call["args"][0],
        "construct_record",
        record["type_id"],
        param["ownership_mode"],
        {"record", "fields"},
    )
    require(
        argument["record"] == record["id"]
        and type(argument["fields"]) is list
        and len(argument["fields"]) == len(rows),
        "invalid wrapper record",
    )
    for field, (decl, witness, _) in zip(argument["fields"], rows, strict=True):
        require(
            type(field) is dict
            and set(field) == {"field", "value"}
            and field["field"] == decl["id"],
            "wrong wrapper field",
        )
        check_value(expr, field["value"], decl["type_id"], witness)
