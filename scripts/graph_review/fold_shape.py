"""Recognize the checked scalar countdown fold without interpreting a graph."""

import re


def require(condition):
    if not condition:
        raise ValueError("unsupported fold shape")


def expression(node, kind, ty, fields):
    require(
        type(node) is dict
        and set(node) == {"id", "type_id", "ownership_mode", "kind", *fields}
    )
    require(type(node["id"]) is str and bool(node["id"]))
    require(
        node["kind"] == kind
        and node["type_id"] == ty
        and node["ownership_mode"] == "value"
    )
    return node


def literal(node):
    expression(node, "int", "i64", {"value"})
    value = node["value"]
    require(
        type(value) is str
        and re.fullmatch(r"0|[1-9][0-9]*", value) is not None
        and len(value) <= 19
    )
    n = int(value)
    require(n <= 9223372036854775807)
    return n


def place(node, identity):
    expression(node, "place", "i64", {"place"})
    require(node["place"] == {"root": identity, "projections": []})


def binary(node, op, ty="i64"):
    expression(node, "binary", ty, {"op", "left", "right"})
    require(node["op"] == op)
    return node["left"], node["right"]


def block(node):
    expression(node, "block", "i64", {"statements", "tail"})
    require(type(node["statements"]) is list)
    return node["statements"], node["tail"]


def binding(node):
    require(
        type(node) is dict and set(node) == {"id", "name", "type_id", "ownership_mode"}
    )
    require(type(node["id"]) is str and bool(node["id"]) and type(node["name"]) is str)
    require(node["type_id"] == "i64" and node["ownership_mode"] == "value")
    return node["id"]


def extract(graph, root):
    try:
        require(
            type(graph) is dict
            and graph.get("schema") == "semaprax.graph.v15"
            and graph.get("view") == {"kind": "module"}
        )
        require(type(root) is str and bool(root) and type(graph.get("nodes")) is list)
        matches = [n for n in graph["nodes"] if type(n) is dict and n.get("id") == root]
        require(len(matches) == 1)
        node = matches[0]
        require(
            node.get("kind") == "function"
            and node.get("identity_origin") == "explicit"
            and node.get("persistent") is True
        )
        require(
            node.get("effects") == []
            and node.get("requires_graph") == []
            and node.get("ensures_graph") == []
            and node.get("calls") == []
        )
        require(
            node.get("return_type_id") == "i64"
            and type(node.get("params")) is list
            and len(node["params"]) == 1
        )
        seed = binding(node["params"][0])
        result = node["result"]
        require(
            type(result) is dict
            and set(result) == {"id", "type_id", "ownership_mode"}
            and result["id"] == node["result_id"]
            and result["type_id"] == "i64"
            and result["ownership_mode"] == "value"
            and type(result["id"]) is str
            and bool(result["id"])
        )
        statements, tail = block(node["body"])
        require(len(statements) == 3)
        first, second, loop = statements
        for item in (first, second):
            require(
                type(item) is dict
                and set(item) == {"kind", "binding", "mutable", "value"}
                and item["kind"] == "let"
                and item["mutable"] is True
            )
        aid, bid = binding(first["binding"]), binding(second["binding"])
        require(len({seed, aid, bid, result["id"]}) == 4)
        if first["value"].get("kind") == "place":
            acc, counter, initial, count_value = (
                aid,
                bid,
                first["value"],
                second["value"],
            )
        else:
            acc, counter, initial, count_value = (
                bid,
                aid,
                second["value"],
                first["value"],
            )
        place(initial, seed)
        count = literal(count_value)
        place(tail, acc)
        require(
            type(loop) is dict
            and set(loop) == {"kind", "condition", "body"}
            and loop["kind"] == "while"
        )
        left, right = binary(loop["condition"], ">", "bool")
        place(left, counter)
        require(literal(right) == 0)
        inner, end = block(loop["body"])
        require(len(inner) == 2 and literal(end) == 0)
        dec, update = inner
        for item, target in ((dec, counter), (update, acc)):
            require(
                type(item) is dict
                and set(item) == {"kind", "target", "value"}
                and item["kind"] == "assign"
                and binding(item["target"]) == target
            )
        left, right = binary(dec["value"], "-")
        place(left, counter)
        require(literal(right) == 1)
        summand, modulus = binary(update["value"], "%")
        product, offset = binary(summand, "+")
        factor, multiplier = binary(product, "*")
        place(factor, acc)
        place(offset, counter)
        return count, literal(multiplier), literal(modulus)
    except (KeyError, TypeError, AttributeError, IndexError, RecursionError) as error:
        raise ValueError("unsupported fold shape") from error
