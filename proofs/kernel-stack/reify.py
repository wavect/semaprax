"""Private graph-v10 reader for Kernel-0 proofs.

The caller supplies a freshly rendered module. Revision metadata, the core
prelude and cleanup control flow remain compiler inputs outside this model.
"""

import re


ARITH = {"+": "add", "-": "sub", "*": "mul", "/": "div", "%": "mod"}
CMP = {"==": "eq", "!=": "ne", "<": "lt", "<=": "le", ">": "gt", ">=": "ge"}
PRELUDE = {
    "core.option": "variant",
    "core.option.none": "variant_case",
    "core.option.some": "variant_case",
    "core.option.some.value": "case_field",
    "core.result": "variant",
    "core.result.ok": "variant_case",
    "core.result.ok.value": "case_field",
    "core.result.err": "variant_case",
    "core.result.err.error": "case_field",
}
EXPR_FIELDS = {
    "int": {"value"},
    "bool": {"value"},
    "place": {"place"},
    "unary": {"op", "value"},
    "binary": {"op", "left", "right"},
    "if": {"condition", "then", "else"},
    "block": {"statements", "tail"},
    "call": {"callee", "args"},
}


def need(ok, message):
    if not ok:
        raise ValueError(message)


def fields(obj, keys):
    need(type(obj) is dict and obj.keys() == keys, "unexpected graph fields")


def array(value):
    need(type(value) is list, "expected graph array")
    return value


def name(value):
    need(type(value) is str and value, "missing graph identity")
    return value


def scoped(owner, category, path):
    return f"declaration:{len(owner.encode())}:{owner}:{category}:{len(path)}:{path}"


def scalar(obj, expected_id):
    need(obj["id"] == expected_id, "structural identity")
    need(obj["ownership_mode"] == "value", "non-value ownership")
    ty = obj["type_id"]
    need(ty in ("i64", "bool"), "non-Kernel-0 type")
    return ty


def binding(obj, expected_id):
    fields(obj, {"id", "name", "type_id", "ownership_mode"})
    name(obj["name"])
    return obj["id"], scalar(obj, expected_id)


def signature(fn, entry, module):
    fields(
        fn,
        {
            "id",
            "kind",
            "name",
            "identity_origin",
            "persistent",
            "params",
            "result_id",
            "result",
            "return_type_id",
            "effects",
            "requires_graph",
            "ensures_graph",
            "calls",
            "body",
            "cleanup",
        },
    )
    owner = fn["id"]
    # A function without `@id` has an identity derived from its module and name.
    derived = fn["identity_origin"] == "automatic"
    need(
        (derived or fn["identity_origin"] == "explicit")
        and fn["persistent"] is not derived
        and type(fn["persistent"]) is bool
        and derived == (owner == f"auto:{module}.{fn['name']}")
        and derived == owner.startswith("auto:"),
        "function identity",
    )
    need(fn["effects"] == [], "effects")
    cleanup = fn["cleanup"]
    need(
        cleanup["schema"] == "semaprax.cleanup-plan.v2"
        and cleanup["kind"] == "cleanup_plan"
        and cleanup["slots"] == []
        and cleanup["entry_state"]["live_owned_parameters"] == [],
        "owned cleanup",
    )
    params = array(fn["params"])
    env = [
        binding(p, scoped(owner, "value:param", str(i))) for i, p in enumerate(params)
    ]
    need(len({p["name"] for p in params}) == len(params), "duplicate parameter name")
    fields(fn["result"], {"id", "type_id", "ownership_mode"})
    ret = scalar(fn["result"], scoped(owner, "value:result", ""))
    need(
        fn["result_id"] == fn["result"]["id"] and fn["return_type_id"] == ret,
        "result identity or type",
    )
    need((owner == entry) == (fn["name"] == "main"), "entry name")
    if owner == entry:
        need(not params and ret == "i64", "entry signature")
    return env, ret


def body(fn, signatures, types):
    owner = fn["id"]
    calls = set()

    def visit(expr, path, env):
        kind = expr["kind"]
        need(kind in EXPR_FIELDS, "unsupported expression")
        fields(expr, {"id", "kind", "type_id", "ownership_mode"} | EXPR_FIELDS[kind])
        ty = scalar(expr, scoped(owner, "expression", path))
        need(ty in types, "missing scalar facts")

        def child(key):
            return visit(expr[key], path + "." + key, env)

        if kind == "int":
            text = expr["value"]
            need(
                type(text) is str and re.fullmatch(r"0|-?[1-9][0-9]{0,18}", text),
                "noncanonical integer",
            )
            n = int(text)
            need(ty == "i64" and -(1 << 63) <= n < 1 << 63, "i64 literal")
            return ("i", n), ty
        if kind == "bool":
            need(ty == "bool" and type(expr["value"]) is bool, "boolean literal")
            return ("b", expr["value"]), ty
        if kind == "place":
            place = expr["place"]
            fields(place, {"root", "projections"})
            need(place["projections"] == [], "projected place")
            for index, (root, bound_type) in enumerate(env):
                if root == place["root"]:
                    need(ty == bound_type, "place type")
                    return ("var", index), ty
            raise ValueError("unbound place")
        if kind == "unary":
            arg, arg_ty = child("value")
            op = expr["op"]
            need(
                ty == arg_ty and (op, ty) in (("-", "i64"), ("!", "bool")), "unary type"
            )
            return ("neg" if op == "-" else "not", arg), ty
        if kind == "binary":
            left, a = child("left")
            right, b = child("right")
            op = expr["op"]
            need(a == b, "operand types")
            if op in ARITH:
                need(a == ty == "i64", "arithmetic type")
                return ("arith", ARITH[op], left, right), ty
            if op in CMP:
                need(
                    ty == "bool" and (a == "i64" or op in ("==", "!=")),
                    "comparison type",
                )
                return ("cmp", CMP[op], left, right), ty
            need(op in ("&&", "||") and a == ty == "bool", "boolean operator")
            return ("and" if op == "&&" else "or", left, right), ty
        if kind == "if":
            cond, c = child("condition")
            yes, y = child("then")
            no, n = child("else")
            need(c == "bool" and y == n == ty, "if type")
            return ("ite", cond, yes, no), ty
        if kind == "block":
            values = []
            for i, stmt in enumerate(array(expr["statements"])):
                fields(stmt, {"kind", "binding", "value"})
                need(stmt["kind"] == "let", "non-let statement")
                slot = f"{path}.s{i}"
                local = binding(stmt["binding"], scoped(owner, "value:local", slot))
                value, value_ty = visit(stmt["value"], slot + ".value", env)
                need(local[1] == value_ty, "initializer type")
                values.append(value)
                env = [local, *env]
            tail, result = child("tail")
            need(result == ty, "block type")
            for value in reversed(values):
                tail = ("letIn", value, tail)
            return tail, ty

        callee = name(expr["callee"])
        need(callee in signatures, "unknown callee")
        index, params, ret = signatures[callee]
        args = array(expr["args"])
        need(ret == ty and len(args) == len(params), "call signature")
        calls.add(callee)
        actual = []
        for i, (arg, (_, expected)) in enumerate(zip(args, params)):
            tree, arg_type = visit(arg, f"{path}.arg.{i}", env)
            need(arg_type == expected, "argument type")
            actual.append(tree)
        return ("call", index, actual), ty

    _, params, ret = signatures[owner]
    need(fn["body"]["kind"] == "block", "function body")
    tree, ty = visit(fn["body"], "body", params)
    need(ty == ret, "function type")

    def clauses(phase, env):
        found = []
        for i, clause in enumerate(array(fn[phase + "_graph"])):
            tree, kind = visit(clause, f"{phase}.{i}", env)
            need(kind == "bool", "contract type")
            found.append(tree)
        return found

    # A postcondition reads the result through index zero.
    requires = clauses("requires", params)
    result = (fn["result"]["id"], ret)
    ensures = clauses("ensures", [result, *params])
    need(fn["calls"] == sorted(calls), "call inventory")
    return {
        "id": owner,
        "params": [t for _, t in params],
        "ret": ret,
        "body": tree,
        "requires": requires,
        "ensures": ensures,
    }


def reify(graph: dict) -> list[dict]:
    """Preserve graph function order. Resolve all signatures before any call."""
    try:
        fields(
            graph,
            {
                "schema",
                "revision",
                "prelude",
                "view",
                "identity",
                "module",
                "permits",
                "entrypoint",
                "type_facts",
                "nodes",
            },
        )
        need(
            graph["schema"] == "semaprax.graph.v10"
            and graph["view"] == {"kind": "module"}
            and graph["permits"] == [],
            "module profile",
        )
        types = set()
        for fact in array(graph["type_facts"]):
            fields(fact, {"id", "type", "facts"})
            ty = fact["id"]
            need(ty in ("i64", "bool") and ty not in types, "type inventory")
            need(
                fact["type"] == {"kind": "primitive", "name": ty}
                and fact["facts"]
                == {
                    "copy": True,
                    "contains_resource": False,
                    "sized": True,
                    "needs_drop": False,
                    "layout_key": f"scalar:{ty}",
                },
                "primitive type facts",
            )
            types.add(ty)
        functions, ids, names = [], set(), set()
        for node in array(graph["nodes"]):
            key = name(node["id"])
            need(
                key not in ids and not key.startswith("declaration:"),
                "declaration identity",
            )
            ids.add(key)
            if key in PRELUDE:
                need(
                    node["kind"] == PRELUDE[key]
                    and node["identity_origin"] == "compiler_owned",
                    "core declaration",
                )
                continue
            need(node["kind"] == "function", "non-function declaration")
            display = name(node["name"])
            need(display not in names, "duplicate function name")
            names.add(display)
            functions.append(node)
        entry = name(graph["entrypoint"])
        need(
            entry in ids and entry not in PRELUDE and PRELUDE.keys() <= ids,
            "missing declarations",
        )
        signatures = {
            fn["id"]: (i, *signature(fn, entry, name(graph["module"])))
            for i, fn in enumerate(functions)
        }
        for _, params, ret in signatures.values():
            need(
                ret in types and all(t in types for _, t in params),
                "signature type facts",
            )
        return [body(fn, signatures, types) for fn in functions]
    except (TypeError, KeyError, RecursionError) as exc:
        raise ValueError("malformed Kernel-0 graph") from exc
