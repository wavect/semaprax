"""Model Option and UTF-8 results with independent tags and exact payload bytes."""

from dataclasses import replace

import z3

import record_utf8
import review
from regression import require

OPTION = {
    f"nominal:11:core.option:1:{len(t)}:{t}": t for t in ("bool", "i64", "string")
}
NONE, SOME = "core.option.none", "core.option.some"


def admitted(ty):
    return ty == "string" or ty in OPTION


def textual(ty):
    return OPTION.get(ty, ty) == "string"


def supported(nodes, node):
    """Admit these results only from one flat record of modeled fields."""
    ty, param = node["return_type_id"], node["params"][0]
    if not admitted(ty):
        return False
    if node["result"]["ownership_mode"] != ("own" if textual(ty) else "value"):
        return False
    rows = [
        n
        for n in nodes.values()
        if n["kind"] == "record" and n["type_id"] == param["type_id"]
    ]
    return len(rows) == 1 and all(
        nodes[key]["type_id"] in ("bool", "i64", "string", *OPTION)
        for key in rows[0]["fields"]
    )


def joinable(ty, choices):
    return admitted(ty) and (choices is not None or not textual(ty))


def construct(lower, node, env, term):
    """Lower a compiler-checked Option constructor to (tag, payload)."""
    kind = OPTION[node["type_id"]]
    require(
        node["variant"] == "core.option" and node["case"] in (NONE, SOME),
        "unsupported variant constructor",
    )
    require(
        kind != "string" or lower.text_choices is not None,
        "unsupported text result model",
    )
    if node["case"] == NONE:
        require(node["fields"] == [], "unexpected None payload")
        # The false tag hides this placeholder from every observation.
        hidden = {"string": "", "bool": z3.BoolVal(False), "i64": z3.IntVal(0)}
        return z3.BoolVal(False), term(kind, hidden[kind])
    require(
        len(node["fields"]) == 1 and node["fields"][0]["field"] == SOME + ".value",
        "Some payload required",
    )
    payload = lower.expr(node["fields"][0]["value"], env)
    require(payload.kind == kind, "Some payload type mismatch")
    return z3.BoolVal(True), payload


def join(ty, condition, left, right, choices):
    """Merge two branch values. Text always retains its complete byte sequence."""
    if ty in OPTION:
        (left_tag, left_item), (right_tag, right_item) = left, right
        kind = OPTION[ty]
        require(left_item.kind == right_item.kind == kind, "Option payload mismatch")
        value = join(kind, condition, left_item.value, right_item.value, choices)
        return z3.If(condition, left_tag, right_tag), replace(left_item, value=value)
    if ty == "string":
        require(choices is not None, "unsupported text result model")
        a, b = (record_utf8.field(value, choices) for value in (left, right))
        return record_utf8.Field(
            z3.If(condition, a.length, b.length),
            z3.If(condition, a.data, b.data),
            choices,
        )
    return z3.If(condition, left, right)


def concrete_text(raw, choices):
    return record_utf8.Field(
        z3.IntVal(len(raw.encode("utf-8"))), record_utf8.encode(raw), choices
    )


def prediction(item, maximum):
    """Decode one concrete result. Return None when its text exceeds the bound."""
    if item.kind in OPTION:
        tag, payload = item.value
        tag = z3.simplify(tag)
        require(z3.is_true(tag) or z3.is_false(tag), "nonconcrete Option tag")
        if z3.is_false(tag):
            return {"case": NONE}
        value = prediction(payload, maximum)
        return None if value is None else {"case": SOME, "value": value}
    if item.kind == "string":
        text = item.value
        if not isinstance(text, str):
            require(isinstance(text, record_utf8.Field), "inexact text result")
            size = z3.simplify(text.length)
            require(z3.is_int_value(size), "nonconcrete text length")
            if size.as_long() > maximum:
                return None
            text = record_utf8.decode(z3.simplify(text.data), maximum)
            require(
                text is not None and len(text.encode("utf-8")) == size.as_long(),
                "nonconcrete text result",
            )
        return {"text": text} if len(text.encode("utf-8")) <= maximum else None
    value = z3.simplify(item.value)
    if item.kind == "bool":
        require(z3.is_true(value) or z3.is_false(value), "nonconcrete boolean")
        return "true" if z3.is_true(value) else "false"
    require(
        item.kind == "i64"
        and z3.is_int_value(value)
        and -(2**63) <= value.as_long() < 2**63,
        "nonconcrete integer",
    )
    return str(value.as_long())


def check_replay(original, wrapped, node, helper, selector):
    """Bind a discarded-result trace wrapper to the complete original graph."""
    old = {n["id"]: n for n in original["nodes"]}
    new = {n["id"]: n for n in wrapped["nodes"]}
    require(
        len(old) == len(original["nodes"])
        and len(new) == len(wrapped["nodes"])
        and selector not in old
        and set(new) == set(old) | {selector}
        and all(review.encode(new[k]) == review.encode(v) for k, v in old.items()),
        "wrapper changed original declarations",
    )
    body = helper["body"]
    require(
        helper["effects"] == helper["requires_graph"] == helper["ensures_graph"] == []
        and body["kind"] == "block"
        and len(body["statements"]) == 1,
        "invalid result wrapper",
    )
    statement, tail = body["statements"][0], body["tail"]
    require(
        statement["kind"] == "let"
        and statement["binding"]["type_id"] == node["return_type_id"]
        and statement["value"]["kind"] == "call"
        and statement["value"]["callee"] == node["id"]
        and tail["kind"] == "int"
        and tail["value"] == "0",
        "invalid result wrapper body",
    )


def check_argument(original, node, call, argument):
    """Independently reconstruct the selected canonical record from checked nodes."""
    import record_contracts

    nodes = {item["id"]: item for item in original["nodes"]}
    require(len(nodes) == len(original["nodes"]), "duplicate original identity")
    param = node["params"][0]
    rows = [
        item
        for item in nodes.values()
        if item.get("kind") == "record" and item.get("type_id") == param["type_id"]
    ]
    require(len(rows) == 1, "record identity differs")
    row = rows[0]
    require(
        row.get("persistent") is True
        and row.get("identity_origin") == "explicit"
        and not row.get("invariants")
        and type(row.get("fields")) is list
        and 1 <= len(row["fields"]) <= 8
        and len(set(row["fields"])) == len(row["fields"]),
        "invalid witness record",
    )
    require(
        type(call.get("args")) is list and len(call["args"]) == 1,
        "invalid witness call",
    )
    value = call["args"][0]
    require(
        value.get("kind") == "construct_record"
        and value.get("record") == row["id"]
        and value.get("type_id") == param["type_id"]
        and value.get("ownership_mode") == param["ownership_mode"]
        and type(value.get("fields")) is list
        and len(value["fields"]) == len(row["fields"]),
        "invalid witness construction",
    )

    def literal(expr, ty):
        require(
            type(expr) is dict
            and expr.get("type_id") == ty
            and expr.get("ownership_mode") == ("own" if textual(ty) else "value"),
            "invalid witness field type",
        )
        if ty in OPTION:
            require(
                expr.get("kind") == "construct_variant"
                and expr.get("variant") == "core.option"
                and type(expr.get("fields")) is list,
                "invalid witness option",
            )
            if expr.get("case") == NONE:
                require(expr["fields"] == [], "invalid none")
                return "None"
            require(
                expr.get("case") == SOME
                and len(expr["fields"]) == 1
                and expr["fields"][0].get("field") == SOME + ".value",
                "invalid some",
            )
            return "Some(" + literal(expr["fields"][0]["value"], OPTION[ty]) + ")"
        if ty == "string":
            require(
                expr.get("kind") == "string"
                and type(expr.get("value")) is str
                and len(expr["value"].encode()) <= record_contracts.MAX_TEXT,
                "invalid witness text",
            )
            return record_contracts.quote_text(expr["value"])
        if ty == "bool":
            require(
                expr.get("kind") == "bool" and type(expr.get("value")) is bool,
                "invalid witness boolean",
            )
            return "true" if expr["value"] else "false"
        require(ty == "i64", "unsupported witness field")
        sign = ""
        if expr.get("kind") == "unary":
            require(expr.get("op") == "-", "invalid witness sign")
            sign, expr = "-", expr.get("value")
        require(
            type(expr) is dict
            and expr.get("kind") == "int"
            and expr.get("type_id") == "i64"
            and expr.get("ownership_mode") == "value"
            and type(expr.get("value")) is str,
            "invalid witness integer",
        )
        raw = sign + expr["value"]
        require(
            raw == str(int(raw)) and -(2**63) <= int(raw) < 2**63,
            "invalid witness integer",
        )
        return raw

    parts = []
    for index, (identity, field) in enumerate(
        zip(row["fields"], value["fields"], strict=True)
    ):
        decl = nodes[identity]
        require(
            decl.get("kind") == "field"
            and decl.get("owner") == row["id"]
            and decl.get("index") == index
            and field.get("field") == identity
            and type(decl.get("name")) is str
            and decl["name"].isascii()
            and decl["name"].isidentifier(),
            "witness field identity differs",
        )
        parts.append(decl["name"] + ": " + literal(field["value"], decl["type_id"]))
    require(
        type(row.get("name")) is str
        and row["name"].isascii()
        and row["name"].isidentifier()
        and argument == row["name"] + " { " + ", ".join(parts) + " }",
        "witness literal differs",
    )
