"""Recognize the compiler's bounded scalar quantifier helper shape."""

import re
from regression import require


def inspect_loop(nodes, callee, phase, *, lists=False, text_lists=False):
    vector = (
        "nominal:8:core.vec:1:6:string" if text_lists else "nominal:8:core.vec:1:3:i64"
    )
    lists = lists or text_lists

    def need(ok):
        require(ok, "unsupported range helper")

    def obj(value):
        need(type(value) is dict)
        return value

    def expr(value, kind, ty, fields, ownership="value"):
        value = obj(value)
        need(
            value.get("kind") == kind
            and value.get("type_id") == ty
            and value.get("ownership_mode") == ownership
            and set(value) == {"id", "kind", "type_id", "ownership_mode", *fields}
        )
        return value

    def literal(value, kind, ty, expected):
        value = expr(value, kind, ty, {"value"})
        need(type(value["value"]) is type(expected) and value["value"] == expected)

    def place(value, identity, ty, ownership="value"):
        value = expr(value, "place", ty, {"place"}, ownership)
        need(value["place"] == {"root": identity, "projections": []})

    def binary(value, operator, ty):
        value = expr(value, "binary", ty, {"op", "left", "right"})
        need(value["op"] == operator)
        return value["left"], value["right"]

    def block(value, ty, count):
        value = expr(value, "block", ty, {"statements", "tail"})
        need(type(value["statements"]) is list and len(value["statements"]) == count)
        return value["statements"], value["tail"]

    def binding(statement, name, ty, mutable):
        statement = obj(statement)
        need(
            statement.get("kind") == "let"
            and set(statement)
            == (
                {"kind", "binding", "value", "mutable"}
                if mutable
                else {"kind", "binding", "value"}
            )
        )
        if mutable:
            need(statement["mutable"] is True)
        item = obj(statement["binding"])
        need(
            set(item) == {"id", "name", "type_id", "ownership_mode"}
            and item["name"] == name
            and item["type_id"] == ty
            and item["ownership_mode"] == "value"
            and type(item["id"]) is str
        )
        return item["id"], statement["value"]

    def assign(statement, target, ty):
        statement = obj(statement)
        need(
            set(statement) == {"kind", "target", "value"}
            and statement["kind"] == "assign"
        )
        destination = obj(statement["target"])
        need(
            destination.get("id") == target
            and destination.get("type_id") == ty
            and destination.get("ownership_mode") == "value"
        )
        return statement["value"]

    def function(node):
        node = obj(node)
        need(
            node.get("kind") == "function"
            and node.get("return_type_id") == "bool"
            and node.get("persistent") is True
            and node.get("identity_origin") == "explicit"
            and node.get("effects") == []
            and type(node.get("params")) is list
            and type(node.get("requires_graph")) is list
            and type(node.get("ensures_graph")) is list
        )
        params = node["params"]
        need(
            all(
                type(p) is dict
                and type(p.get("id")) is str
                and (
                    (
                        p.get("type_id")
                        in (("i64", "bool", "usize") if lists else ("i64", "bool"))
                        and p.get("ownership_mode") == "value"
                    )
                    or (
                        lists
                        and p.get("type_id") == vector
                        and p.get("ownership_mode") == "borrow"
                    )
                )
                for p in params
            )
        )
        need(len({p["id"] for p in params}) == len(params))
        return params

    need(
        type(nodes) is dict and phase in ("requires", "ensures") and type(callee) is str
    )
    match = re.fullmatch(
        r"quantifier:" + phase + r":.+#(forall|exists)_[1-9][0-9]*", callee
    )
    need(match is not None and callee in nodes)
    quantifier = match.group(1)
    loop = nodes[callee]
    params = function(loop)
    index_type = params[0]["type_id"] if params else None
    need(
        loop.get("id") == callee
        and loop.get("name") == callee.rsplit("#", 1)[1]
        and len(params) >= 2
        and index_type in (("i64", "usize") if lists else ("i64",))
        and params[1]["type_id"] == index_type
        and params[0]["ownership_mode"] == params[1]["ownership_mode"] == "value"
        and loop["requires_graph"] == []
        and loop["ensures_graph"] == []
    )
    at_id = callee + "_at"
    need(loop.get("calls") == [at_id] and at_id in nodes)
    at = nodes[at_id]
    at_params = function(at)
    need(
        at.get("id") == at_id
        and at.get("name") == loop["name"] + "_at"
        and len(at_params) == len(params) - 1
        and at_params[0]["type_id"] == index_type
        and [(p["type_id"], p["ownership_mode"]) for p in at_params[1:]]
        == [(p["type_id"], p["ownership_mode"]) for p in params[2:]]
    )
    _, predicate = block(at.get("body"), "bool", 0)
    contracts = at[phase + "_graph"]
    other = "ensures" if phase == "requires" else "requires"
    need(at[other + "_graph"] == [])
    if len(contracts) == 1:
        need(quantifier == "forall")
        literal(predicate, "bool", "bool", True)
        mode = "checked"
    else:
        need(contracts == [] and predicate.get("type_id") == "bool")
        mode = "all" if quantifier == "forall" else "any"

    statements, tail = block(loop.get("body"), "bool", 2 if mode == "checked" else 3)
    counter, initial = binding(statements[0], "quantified_at", index_type, True)
    place(initial, params[0]["id"], index_type)
    need(counter not in {p["id"] for p in params})
    if mode == "checked":
        literal(tail, "bool", "bool", True)
        while_stmt = obj(statements[1])
    else:
        held, initial = binding(statements[1], "quantified_held", "bool", True)
        need(held != counter and held not in {p["id"] for p in params})
        literal(initial, "bool", "bool", mode == "all")
        place(tail, held, "bool")
        while_stmt = obj(statements[2])
    need(
        set(while_stmt) == {"kind", "condition", "body"}
        and while_stmt["kind"] == "while"
    )
    condition = while_stmt["condition"]
    if mode != "checked":
        condition, guard = binary(condition, "&&", "bool")
        if mode == "any":
            guard = expr(guard, "unary", "bool", {"op", "value"})
            need(guard["op"] == "!")
            guard = guard["value"]
        place(guard, held, "bool")
    left, right = binary(condition, "<", "bool")
    place(left, counter, index_type)
    place(right, params[1]["id"], index_type)
    body, body_tail = block(while_stmt["body"], "i64", 2)
    literal(body_tail, "int", "i64", "0")
    if mode == "checked":
        _, call = binding(body[0], "quantified_held", "bool", False)
    else:
        first = obj(body[0])
        need(first.get("kind") == "let" and set(first) == {"kind", "binding", "value"})
        temporary = obj(first["binding"])
        need(
            temporary.get("type_id") == "i64"
            and temporary.get("ownership_mode") == "value"
            and type(temporary.get("id")) is str
            and temporary["id"] not in {held, counter, *(p["id"] for p in params)}
        )
        branch = expr(first["value"], "if", "i64", {"condition", "then", "else"})
        call = branch["condition"]
        if mode == "all":
            call = expr(call, "unary", "bool", {"op", "value"})
            need(call["op"] == "!")
            call = call["value"]
        then, end = block(branch["then"], "i64", 1)
        literal(end, "int", "i64", "0")
        literal(assign(then[0], held, "bool"), "bool", "bool", mode == "any")
        _, end = block(branch["else"], "i64", 0)
        literal(end, "int", "i64", "0")
    call = expr(call, "call", "bool", {"callee", "args"})
    need(
        call["callee"] == at_id
        and type(call["args"]) is list
        and len(call["args"]) == len(at_params)
    )
    place(call["args"][0], counter, index_type)
    for arg, param in zip(call["args"][1:], params[2:]):
        place(arg, param["id"], param["type_id"], param["ownership_mode"])
    increment = assign(body[1], counter, index_type)
    left, right = binary(increment, "+", index_type)
    place(left, counter, index_type)
    literal(right, "usize" if index_type == "usize" else "int", index_type, "1")
    return mode, at
