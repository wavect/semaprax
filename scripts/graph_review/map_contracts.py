"""Finite cardinalities with symbolic signed or UTF-8 keys, values and scalar arguments."""

import z3
import record_utf8

from list_contracts import solve
from map_replay import replay
from map_terms import MAP, TEXT_MAP, LO, HI, Table, term
from regression import require

BOUND = 4
REPLAY_BYTES = 256


def sizes(node):
    """Cover every permitted map size. Never assume a size for an unbounded input."""
    params = node["params"]
    require(
        node["return_type_id"] in ("i64", "usize", "bool")
        and node["ensures_graph"]
        and len(node["requires_graph"]) + len(node["ensures_graph"]) <= 32
        and len(params) <= 8,
        "unsupported map function signature",
    )
    borrowed = bool(params and params[0]["type_id"] in (MAP, TEXT_MAP))
    require(
        all(
            (p["type_id"], p["ownership_mode"]) in (("i64", "value"), ("string", "own"))
            for p in params[int(borrowed) :]
        ),
        "unsupported map scalar parameter",
    )
    if not borrowed:
        return [None]
    first = next(iter(node["requires_graph"]), {})
    left, right = first.get("left", {}), first.get("right", {})
    require(
        params[0]["ownership_mode"] == "borrow"
        and first.get("kind") == "binary"
        and first.get("op") == "<="
        and left.get("kind") == "call"
        and left.get("callee")
        == (
            "core.map.len"
            if params[0]["type_id"] == TEXT_MAP
            else "core.collection.map.len.v2"
        )
        and len(left["args"]) == 1
        and left["args"][0]["kind"] == "place"
        and left["args"][0]["place"] == dict(root=params[0]["id"], projections=[])
        and right.get("kind") == "usize"
        and 0 <= int(right["value"]) <= BOUND,
        "unsupported map length bound",
    )
    return range(int(right["value"]) + 1)


def check_size(node, length):
    parameters = iter(node["params"])
    env, constraints, safety = {}, [], []

    def signed(name):
        x = z3.Int(name)
        constraints.append(z3.And(LO <= x, x <= HI))
        return x

    def text(name):
        # The replay byte cap never restricts the proof domain.
        x = z3.String(name)
        constraints.append(z3.InRe(x, record_utf8.valid_utf8()))
        return x

    # Strict order represents every possible finite lookup table once.
    # Each solver character is one unsigned UTF-8 byte offset by 256.
    pairs = None
    if length is not None:
        parameter = next(parameters)
        textual = parameter["type_id"] == TEXT_MAP
        key = text if textual else signed
        pairs = [(key(f"k{i}"), signed(f"v{i}")) for i in range(length)]
        constraints.extend(a[0] < b[0] for a, b in zip(pairs, pairs[1:]))
        env[parameter["id"]] = Table(pairs, None, text=textual)
    args = []
    for i, parameter in enumerate(parameters):
        scalar = text if parameter["type_id"] == "string" else signed
        env[parameter["id"]] = scalar(f"arg{i}")
        args.append(env[parameter["id"]])

    domain = z3.BoolVal(True)
    for clause in node["requires_graph"]:
        domain = z3.And(domain, term(clause, env, safety, domain))
    env[node["result_id"]] = term(node["body"], env, safety, domain)
    clauses = []
    reached = domain
    for clause in node["ensures_graph"]:
        passed = term(clause, env, safety, reached)
        clauses.append(passed)
        reached = z3.And(reached, passed)

    # Prove definedness separately, under each operation's exact lazy guard.
    # An arithmetic or capacity fault cannot masquerade as a valid result.
    if safety:
        state, _ = solve([*constraints, z3.Not(z3.And(*safety))])
        require(state != z3.unknown, "solver_unknown")
        require(state == z3.unsat, "map operation may fail")
    state, model = solve([*constraints, domain, z3.Not(z3.And(*clauses))])
    require(state != z3.unknown, "solver_unknown")
    if state == z3.unsat:
        state, _ = solve([*constraints, domain])
        require(state != z3.unknown, "solver_unknown")
        return ("proved" if state == z3.sat else "excluded"), None

    def concrete(value):
        actual = model.eval(value, model_completion=True)
        if z3.is_string(actual):
            decoded = record_utf8.decode(actual, REPLAY_BYTES)
            require(decoded is not None, "unsupported map witness text")
            return decoded
        return actual.as_long()

    index = next(
        i
        for i, c in enumerate(clauses)
        if z3.is_false(model.eval(c, model_completion=True))
    )
    return "refuted", (
        [[concrete(k), concrete(v)] for k, v in pairs] if pairs is not None else None,
        [concrete(x) for x in args],
        "ensures",
        index,
    )


def analyze(compiler, data, binary, graph, declarations):
    nodes = {n["id"]: n for n in declarations}
    rows = [dict(id=k, status="incomplete") for k in nodes]
    report = dict(
        engine="map_contracts",
        status="incomplete",
        functions=rows,
        templates=[],
        scope=dict(
            map="Map<i64, i64>",
            max_borrowed_length=BOUND,
            keys="strictly increasing signed i64",
            allocation="assuming sufficient memory",
        ),
    )
    if any(
        op.startswith("core.map.")
        for node in declarations
        for op in node.get("calls", [])
    ):
        mixed = any(
            op.startswith("core.collection.map.")
            for node in declarations
            for op in node.get("calls", [])
        )
        report["scope"].update(
            map="Map<string, i64>" + (" and Map<i64, i64>" if mixed else ""),
            keys="strictly increasing unsigned UTF-8 bytes"
            + (" or signed i64" if mixed else ""),
            text_domain="all valid UTF-8 without normalization",
            max_replay_bytes_per_string=REPLAY_BYTES,
        )
    row = None
    try:
        require(
            graph["view"] == {"kind": "module"}
            and not graph["permits"]
            and all(
                n["kind"] == "function" or n.get("identity_origin") == "compiler_owned"
                for n in graph["nodes"]
            )
            and len(nodes) == len(declarations) <= 16
            and all(
                n["kind"] == "function"
                and not n["effects"]
                and n["persistent"]
                and n["identity_origin"] == "explicit"
                for n in declarations
            ),
            "unsupported map module",
        )
        for node, row in zip(declarations, rows, strict=True):
            obligations = row["obligations"] = []
            for length in sizes(node):
                status, witness = check_size(node, length)
                item = dict(length=length, status=status)
                obligations.append(item)
                if witness is not None:
                    item["replay"] = replay(
                        compiler, binary, data, nodes, node["id"], *witness
                    )
                    row["status"] = "refuted"
                    return dict(report, status="refuted")
            require(any(o["status"] == "proved" for o in obligations), "empty_domain")
            row["status"] = "proved"
    except ValueError as error:
        if not (
            str(error).startswith("unsupported map")
            or str(error)
            in ("solver_unknown", "map operation may fail", "empty_domain")
        ):
            raise
        if row is not None:
            row["reason"] = str(error)
        return dict(report, reason=str(error))
    return dict(report, status="proved")
