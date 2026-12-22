"""Closed checked-graph fragment, represented without embedding graph text in Lean."""

import z3

OPS = {"<": "lt", ">": "gt", "<=": "le", ">=": "ge", "==": "eq", "!=": "ne"}
FLIP = {"lt": "ge", "ge": "lt", "gt": "le", "le": "gt", "eq": "ne", "ne": "eq"}


def need(ok, message):
    if not ok:
        raise ValueError(message)


def reify(doc):
    need(doc["schema"] == "semaprax.graph.v10", "graph version")
    matches = [row for row in doc["nodes"] if row.get("id") == "app.select"]
    need(len(matches) == 1, "root identity")
    fn = matches[0]
    need(
        fn["kind"] == "function"
        and fn["persistent"] is True
        and fn["return_type_id"] == "i64"
        and all(
            fn[k] == [] for k in ("effects", "calls", "requires_graph", "ensures_graph")
        ),
        "root profile",
    )
    params = fn["params"]
    need(
        len(params) == 2
        and all(
            p["type_id"] == "i64" and p["ownership_mode"] == "value" for p in params
        ),
        "parameters",
    )
    ids = [p["id"] for p in params]
    need(
        all(isinstance(i, str) and i for i in ids) and len(set(ids)) == 2,
        "parameter identities",
    )
    names = {ids[0]: ("x",), ids[1]: ("y",)}
    seen = set()

    def enter(node, typ):
        need(isinstance(node, dict) and node["type_id"] == typ, "expression type")
        identity = node["id"]
        need(
            isinstance(identity, str)
            and identity
            and identity not in seen
            and identity not in names,
            "duplicate expression identity",
        )
        seen.add(identity)
        need(len(seen) <= 32, "expression budget")

    def value(node):
        enter(node, "i64")
        kind = node["kind"]
        if kind == "block":
            need(node["statements"] == [], "block statements")
            return value(node["tail"])
        if kind == "place":
            p = node["place"]
            need(p["projections"] == [] and p["root"] in names, "invalid place")
            return names[p["root"]]
        if kind == "int":
            text = node["value"]
            need(
                isinstance(text, str) and text.isascii() and text.isdecimal(),
                "invalid literal",
            )
            n = int(text)
            need(str(n) == text and 0 <= n < 2**63, "literal range")
            return ("literal", n)
        if kind == "if":
            pred = node["condition"]
            enter(pred, "bool")
            need(
                pred["kind"] == "binary" and pred["op"] in OPS, "unsupported predicate"
            )
            return (
                "choose",
                OPS[pred["op"]],
                value(pred["left"]),
                value(pred["right"]),
                value(node["then"]),
                value(node["else"]),
            )
        raise ValueError("unsupported graph expression")

    return value(fn["body"])


def lean(tree):
    k = tree[0]
    if k in ("x", "y"):
        return f"GraphExpr.Expr.{k}"
    if k == "literal":
        return f"(GraphExpr.Expr.literal (BitVec.ofNat 64 {tree[1]}))"
    need(k == "choose", "invalid tree")
    return (
        f"(GraphExpr.Expr.choose GraphExpr.Op.{tree[1]} "
        + " ".join(lean(i) for i in tree[2:])
        + ")"
    )


def expression(tree, x, y):
    kind = tree[0]
    if kind == "x":
        return x
    if kind == "y":
        return y
    if kind == "literal":
        return z3.BitVecVal(tree[1], 64)
    need(kind == "choose", "invalid tree")
    a, b, yes, no = (expression(child, x, y) for child in tree[2:])
    cond = {
        "lt": lambda: a < b,
        "gt": lambda: a > b,
        "le": lambda: a <= b,
        "ge": lambda: a >= b,
        "eq": lambda: a == b,
        "ne": lambda: a != b,
    }[tree[1]]()
    return z3.If(cond, yes, no)


def mutate(tree):
    need(tree[0] == "choose", "no root predicate for mutation")
    return ("choose", FLIP[tree[1]], *tree[2:])


def witness(tree):
    x, y = z3.BitVecs("mutation_x mutation_y", 64)
    solver = z3.SolverFor("QF_BV")
    solver.set(timeout=10000)
    solver.add(expression(tree, x, y) != expression(mutate(tree), x, y))
    need(solver.check() == z3.sat, "mutation lacks witnessed difference")
    model = solver.model()
    return tuple(model.eval(v, model_completion=True).as_long() for v in (x, y))
