"""Locate direct i64 parameter divisors in a checked function body.

This is syntactic evidence. It does not assert reachability, infer contracts,
claim a divisor can be zero, or choose an edit.
"""


def review_divisors(node):
    if (
        type(node) is not dict
        or node.get("kind") != "function"
        or type(node.get("id")) is not str
        or not node["id"]
    ):
        raise ValueError("expected function identity")
    params = node.get("params")
    requires = node.get("requires_graph")
    if type(params) is not list or type(requires) is not list:
        raise ValueError("missing checked parameters or requires")
    identities = set()
    eligible = set()
    for param in params:
        if (
            type(param) is not dict
            or type(param.get("id")) is not str
            or not param["id"]
            or param["id"] in identities
        ):
            raise ValueError("invalid parameter identity")
        identities.add(param["id"])
        if param.get("type_id") == "i64" and param.get("ownership_mode") == "value":
            eligible.add(param["id"])
    if requires:
        return []
    findings = []
    seen = set()

    def expression(expr):
        if (
            type(expr) is not dict
            or type(expr.get("id")) is not str
            or not expr["id"]
            or type(expr.get("kind")) is not str
            or type(expr.get("type_id")) is not str
            or type(expr.get("ownership_mode")) is not str
        ):
            raise ValueError("invalid checked expression")
        if expr["id"] in seen:
            raise ValueError("duplicate expression identity")
        seen.add(expr["id"])
        kind = expr["kind"]
        if kind == "binary":
            left, right = expr.get("left"), expr.get("right")
            if (
                expr.get("op") in ("/", "%")
                and expr["type_id"] == "i64"
                and expr["ownership_mode"] == "value"
                and type(right) is dict
                and right.get("kind") == "place"
                and right.get("type_id") == "i64"
                and right.get("ownership_mode") == "value"
            ):
                place = right.get("place")
                if (
                    type(place) is dict
                    and set(place) == {"root", "projections"}
                    and type(place["root"]) is str
                    and place["root"] in eligible
                    and place["projections"] == []
                ):
                    findings.append(
                        {"id": expr["id"], "parameter": place["root"], "op": expr["op"]}
                    )
            expression(left)
            expression(right)
        elif kind == "unary":
            expression(expr.get("value"))
        elif kind == "if":
            for key in ("condition", "then", "else"):
                expression(expr.get(key))
        elif kind == "call":
            args = expr.get("args")
            if type(args) is not list:
                raise ValueError("invalid call arguments")
            for arg in args:
                expression(arg)
        elif kind == "block":
            statements = expr.get("statements")
            if type(statements) is not list:
                raise ValueError("invalid block")
            for stmt in statements:
                if type(stmt) is not dict:
                    raise ValueError("invalid statement")
                if stmt.get("kind") in ("let", "assign", "copy_discard"):
                    expression(stmt.get("value"))
                elif stmt.get("kind") == "while":
                    expression(stmt.get("condition"))
                    expression(stmt.get("body"))
                elif stmt.get("kind") == "unsafe":
                    expression(stmt.get("body"))
            expression(expr.get("tail"))
        # Other graph kinds are deliberately opaque. Never scan metadata,
        # contracts, projections or arbitrary nested JSON for expressions.

    expression(node.get("body"))
    return findings
