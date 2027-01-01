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
    return _extract(graph, root, contracted=False)


def extract_contracted(graph, root):
    return _extract(graph, root, contracted=True)


def _call_free(value):
    pending = [value]
    visited = 0
    while pending:
        visited += 1
        require(visited <= 200000)
        item = pending.pop()
        if type(item) is dict:
            kind = item.get("kind")
            require(
                type(kind) is not str
                or not (
                    kind == "call"
                    or kind == "call_instance"
                    or kind == "invoke"
                    or kind.endswith("_call")
                )
            )
            pending.extend(item.values())
        elif type(item) is list:
            pending.extend(item)


def _extract(graph, root, *, contracted):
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
        requires, ensures = node.get("requires_graph"), node.get("ensures_graph")
        require(node.get("effects") == [] and node.get("calls") == [])
        require(type(requires) is list and type(ensures) is list)
        if contracted:
            _call_free([requires, ensures])
        else:
            require(requires == [] and ensures == [])
        require(
            node.get("return_type_id") == "i64"
            and type(node.get("params")) is list
            and (len(node["params"]) == 1 or contracted and len(node["params"]) == 2)
        )
        params = [binding(param) for param in node["params"]]
        require(len(set(params)) == len(params))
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
        require(len(set(params + [aid, bid, result["id"]])) == len(params) + 3)
        # Both runtime initializers are places. The returned local
        # distinguishes the accumulator, independently of let order.
        expression(tail, "place", "i64", {"place"})
        require(type(tail["place"]) is dict)
        if tail["place"].get("root") == aid:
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
        place(tail, acc)
        if len(params) == 1:
            place(initial, params[0])
            count = literal(count_value)
        else:
            expression(initial, "place", "i64", {"place"})
            require(type(initial["place"]) is dict)
            index = 0 if initial["place"].get("root") == params[0] else 1
            place(initial, params[index])
            place(count_value, params[1 - index])
            count = {"seed_index": index, "count_index": 1 - index}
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
        if type(offset) is dict and offset.get("kind") == "int":
            return count, literal(multiplier), literal(modulus), literal(offset)
        place(offset, counter)
        return count, literal(multiplier), literal(modulus)
    except (KeyError, TypeError, AttributeError, IndexError, RecursionError) as error:
        raise ValueError("unsupported fold shape") from error
