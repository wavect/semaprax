"""Strict translation of checked comparison graphs and selected A64 words."""

import z3


def require(ok, message):
    if not ok:
        raise ValueError(message)


def graph_value(graph, x, y):
    rows = [n for n in graph["nodes"] if n.get("id") == "app.select"]
    require(
        len(rows) == 1 and graph["schema"] == "semaprax.graph.v10",
        "graph version or root",
    )
    fn = rows[0]
    params = fn["params"]
    require(
        fn["kind"] == "function"
        and fn["persistent"]
        and fn["return_type_id"] == "i64"
        and len(params) == 2
        and all(
            p["type_id"] == "i64" and p["ownership_mode"] == "value" for p in params
        )
        and not any(
            fn[k] for k in ("effects", "calls", "requires_graph", "ensures_graph")
        ),
        "unsupported signature or effects",
    )
    require(params[0]["id"] != params[1]["id"], "aliased parameters")
    env = {params[0]["id"]: x, params[1]["id"]: y}
    visited = 0

    def expr(node):
        nonlocal visited
        visited += 1
        require(visited <= 256, "graph expression budget")
        kind = node["kind"]
        typ = node["type_id"]
        if kind == "block":
            require(not node["statements"], "block statements")
            val, out = expr(node["tail"])
            require(out == typ, "block type")
            return val, out
        if kind == "place":
            p = node["place"]
            require(typ == "i64" and not p["projections"] and p["root"] in env, "place")
            return env[p["root"]], typ
        if kind == "int":
            value = int(node["value"])
            require(
                typ == "i64" and 0 <= value < 2**63 and str(value) == node["value"],
                "literal",
            )
            return z3.BitVecVal(value, 64), typ
        if kind == "if":
            cond, ct = expr(node["condition"])
            yes, yt = expr(node["then"])
            no, nt = expr(node["else"])
            require(ct == "bool" and yt == nt == typ == "i64", "if types")
            return z3.If(cond, yes, no), typ
        if kind == "binary" and node["op"] in ("<", ">", "<=", ">=", "==", "!="):
            a, at = expr(node["left"])
            b, bt = expr(node["right"])
            require(at == bt == "i64" and typ == "bool", "comparison types")
            op = node["op"]
            return {
                "<": lambda: a < b,
                ">": lambda: a > b,
                "<=": lambda: a <= b,
                ">=": lambda: a >= b,
                "==": lambda: a == b,
                "!=": lambda: a != b,
            }[op](), typ
        raise ValueError("unsupported graph expression")

    result, typ = expr(fn["body"])
    require(typ == "i64", "result type")
    return result


def machine(words, x, y):
    require(1 < len(words) <= 64 and words[-1] == 0xD65F03C0, "missing RET X30")
    regs = {0: x, 1: y, 31: z3.BitVecVal(0, 64)}
    flags = None
    for w in words[:-1]:
        rd, rn, rm = w & 31, (w >> 5) & 31, (w >> 16) & 31
        if w & 0xFFE0FC1F == 0xEB00001F or w & 0xFFC0001F == 0xF100001F:
            require(rn != 31 and rn in regs, "uninitialized or SP compare")
            if w >> 24 == 0xEB:
                require(rm in regs, "uninitialized comparison operand")
                b = regs[rm]
            else:
                b = z3.BitVecVal((w >> 10) & 4095, 64)
            a = regs[rn]
            flags = {
                0: a == b,
                1: a != b,
                2: z3.UGE(a, b),
                3: z3.ULT(a, b),
                10: a >= b,
                11: a < b,
                12: a > b,
                13: a <= b,
            }
        elif w & 0xFFE00000 == 0x52800000 and (rd == 0 or 8 <= rd <= 17):
            regs[rd] = z3.BitVecVal((w >> 5) & 65535, 64)
        elif w & 0xFFE00800 == 0x9A800000 and (rd == 0 or 8 <= rd <= 17):
            cond = (w >> 12) & 15
            require(
                flags is not None and cond in flags and rn in regs and rm in regs,
                "select state",
            )
            regs[rd] = z3.If(flags[cond], regs[rn], regs[rm] + ((w >> 10) & 1))
        else:
            raise ValueError(f"unsupported A64 word {w:08x}")
    return regs[0]


def solve(condition, wanted):
    solver = z3.SolverFor("QF_BV")
    solver.set(timeout=10000)
    solver.add(condition)
    outcome = solver.check()
    require(outcome == wanted, f"solver returned {outcome}, expected {wanted}")
    return str(outcome)


def validate(graph, words):
    x, y = z3.BitVecs("x y", 64)
    expected = graph_value(graph, x, y)
    actual = machine(words, x, y)
    return solve(actual != expected, z3.unsat)
