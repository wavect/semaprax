"""Check every admitted length with symbolic signed elements and replay faults."""

import operator
import z3

import body_proof
import list_clone
import list_replay
import range_shape
from regression import require

VECTOR = "nominal:8:core.vec:1:3:i64"
BOUND = 8
COMPARE = {
    "==": operator.eq,
    "!=": operator.ne,
    "<": operator.lt,
    "<=": operator.le,
    ">": operator.gt,
    ">=": operator.ge,
}


def need(ok):
    require(ok, "unsupported list profile")


def place(expr):
    need(expr["kind"] == "place" and not expr["place"]["projections"])
    return expr["place"]["root"]


def argument(call, callee):
    need(call["kind"] == "call" and call["callee"] == callee and len(call["args"]) == 1)
    return call["args"][0]


def profile(nodes, target):
    param, body = target["params"][0], target["body"]
    need(
        param["ownership_mode"] == "borrow"
        and param["type_id"] == VECTOR
        and body["kind"] == "block"
        and body["ownership_mode"] == "own"
        and target["requires_graph"]
        and target["ensures_graph"]
    )
    first = target["requires_graph"][0]
    need(
        first["kind"] == "binary"
        and first["op"] == "<="
        and place(argument(first["left"], "core.vec.len")) == param["id"]
        and first["right"]["kind"] == "usize"
    )
    limit = int(first["right"]["value"])
    require(0 <= limit <= BOUND, "unsupported list length bound")
    statements = body["statements"]
    if statements:
        need(len(statements) == 2)
        let, assign = statements
        need(
            let["kind"] == "let"
            and let.get("mutable") is True
            and assign["kind"] == "assign"
            and assign["target"] == let["binding"]
            and place(body["tail"]) == let["binding"]["id"]
            and place(argument(assign["value"], "core.vec.sort"))
            == let["binding"]["id"]
        )
        copy = let["value"]
    else:
        copy = body["tail"]
    need(
        copy["kind"] == "call"
        and copy["callee"] in nodes
        and place(argument(copy, copy["callee"])) == param["id"]
        and list_clone.inspect_clone(nodes[copy["callee"]])
    )
    return limit, bool(statements), copy["callee"]


def sorted_elements(values, path):
    # core.vec.sort returns the unique ascending permutation. Give every
    # output a distinct input position, including when values repeat.
    output = [z3.Int(f"y{i}") for i in range(len(values))]
    positions = [z3.Int(f"p{i}") for i in range(len(values))]
    if positions:
        path.append(z3.Distinct(*positions))
    for pos, item in zip(positions, output, strict=True):
        path.append(
            z3.Or(*[z3.And(pos == j, item == value) for j, value in enumerate(values)])
        )
    path.extend(a <= b for a, b in zip(output, output[1:]))
    return output


class Fault(Exception):
    pass


def term(expr, env):
    kind = expr["kind"]
    if kind == "place":
        key = place(expr)
        need(key in env)
        return env[key]
    if kind == "usize":
        value = int(expr["value"])
        need(0 <= value <= 2**32 - 1)
        return value
    if kind == "int":
        return z3.IntVal(expr["value"])
    if kind == "call":
        if expr["callee"] == "core.vec.len":
            return len(term(argument(expr, "core.vec.len"), env))
        need(expr["callee"] == "core.vec.get" and len(expr["args"]) == 2)
        items, index = [term(arg, env) for arg in expr["args"]]
        need(type(index) is int)
        if not 0 <= index < len(items):
            raise Fault("vec", "adapter")
        return items[index]
    need(kind == "binary")
    op = expr["op"]
    need(op in COMPARE or (op == "-" and expr["type_id"] == "usize"))
    need(
        expr["left"]["type_id"] == expr["right"]["type_id"]
        and expr["left"]["type_id"] in ("usize", "i64")
    )
    left = term(expr["left"], env)
    right = term(expr["right"], env)
    if op == "-":
        if left < right:
            raise Fault("arithmetic", "arithmetic")
        return left - right
    return COMPARE[op](left, right)


def clauses(nodes, target, env, phase, used):
    for clause in target[phase + "_graph"]:
        outer = dict(function=target["id"], phase=phase, clause=clause["id"])
        if clause["kind"] == "call" and clause["callee"].startswith("quantifier:"):
            key = clause["callee"]
            need(key.rsplit("#", 1)[0] == f"quantifier:{phase}:{target['id']}")
            mode, at = range_shape.inspect_loop(nodes, key, phase, lists=True)
            need(mode == "checked" and at["params"][0]["type_id"] == "usize")
            used.update([key, at["id"]])
            args = clause["args"]
            need(
                len(args) == len(at["params"]) + 1
                and args[0]["kind"] == "usize"
                and args[1]["kind"] == "call"
                and args[1]["callee"] == "core.vec.len"
                and all(
                    arg["kind"] == "place" and arg["type_id"] == VECTOR
                    for arg in args[2:]
                )
            )
            start, stop, *captures = [term(arg, env) for arg in args]
            need(start <= BOUND and stop <= BOUND)
            predicate = at[phase + "_graph"][0]
            for i in range(start, stop):
                local = {
                    p["id"]: v
                    for p, v in zip(at["params"], [i, *captures], strict=True)
                }
                inner = dict(function=at["id"], phase=phase, clause=predicate["id"])
                yield predicate, local, inner, outer, i
            yield None, env, outer, None, None
        else:
            yield clause, env, outer, None, None


def solve(conditions):
    solver = z3.Solver()
    solver.set(
        timeout=body_proof.TIMEOUT_MS, rlimit=body_proof.RESOURCE_LIMIT, random_seed=0
    )
    solver.add(*conditions)
    state = solver.check()
    return state, solver.model() if state == z3.sat else None


def check_length(nodes, target, length, sort, used):
    values = [z3.Int(f"x{i}") for i in range(length)]
    env = {target["params"][0]["id"]: values}
    path = [z3.And(x >= -(1 << 63), x < 1 << 63) for x in values]
    events, failures = [], []
    domain = None
    for phase in ("requires", "ensures"):
        if phase == "ensures":
            domain = list(path)
            env[target["result_id"]] = sorted_elements(values, path) if sort else values
        for expr, local, site, outer, index in clauses(nodes, target, env, phase, used):
            require(len(events) < 63, "unsupported list event budget")
            try:
                passed = True if expr is None else term(expr, local)
                fault = None
            except Fault as problem:
                passed = False
                fault = problem.args
            if fault or phase == "ensures":
                # Each postcondition must hold. Choose the first false one in
                # execution order after solving their joint negation.
                condition = (
                    z3.And(*path, z3.Not(passed))
                    if phase == "requires"
                    else z3.Not(passed)
                )
                failures.append((condition, len(events), site, outer, index, fault))
            events.append(dict(site, outcome="passed"))
            if phase == "requires":
                path.append(passed)
    faults = [f[0] for f in failures if f[2]["phase"] == "requires"]
    violations = [f[0] for f in failures if f[2]["phase"] == "ensures"]
    state, model = solve([z3.Or(*faults, z3.And(*path, z3.Or(*violations)))])
    if state == z3.unknown:
        return "solver_unknown", None
    if state == z3.unsat:
        state, _ = solve(domain)
        if state == z3.unknown:
            return "solver_unknown", None
        return ("proved" if state == z3.sat else "excluded"), None
    _, count, site, outer, index, fault = next(
        f for f in failures if z3.is_true(model.eval(f[0], model_completion=True))
    )
    trace = events[:count] + [dict(site, outcome="aborted" if fault else "failed")]
    if outer:
        trace.append(dict(outer, outcome="aborted"))
    domain_id, category = fault or ("contract", "contract")
    status = {
        "schema": "semaprax.status.v1",
        "class": category,
        "domain_id": f"semaprax.{domain_id}.v1",
        "code": 2,
        "retryable": False,
    }
    failure = dict(site, status=status)
    if index is not None:
        failure["index"] = index
    return "refuted", (
        [model.eval(x, model_completion=True).as_long() for x in values],
        failure,
        trace,
    )


def entry_row(entry):
    body = entry["body"]
    need(
        not entry["params"]
        and entry["return_type_id"] == "i64"
        and not entry["requires_graph"]
        and body["kind"] == "block"
        and not body["statements"]
        and body["tail"]["kind"] == "int"
        and entry["ensures_graph"]
    )
    env = {entry["result_id"]: term(body["tail"], {})}
    for clause in entry["ensures_graph"]:
        need(
            clause["kind"] == "binary"
            and clause["op"] in COMPARE
            and all(clause[k]["kind"] in ("place", "int") for k in ("left", "right"))
            and z3.is_true(z3.simplify(term(clause, env)))
        )
    return dict(id=entry["id"], status="proved")


def analyze(compiler, data, binary, graph, declarations):
    nodes = {n["id"]: n for n in declarations}
    report = dict(
        engine="list_contracts",
        status="incomplete",
        templates=[],
        functions=[dict(id=k, status="incomplete") for k in nodes],
    )
    try:
        need(
            graph["view"] == {"kind": "module"}
            and all(
                n["kind"] == "function" or n.get("identity_origin") == "compiler_owned"
                for n in graph["nodes"]
            )
            and not graph["permits"]
            and len(nodes) == len(declarations) <= 24
            and all(
                n["kind"] == "function"
                and not n["effects"]
                and n["persistent"]
                and n["identity_origin"] == "explicit"
                for n in declarations
            )
        )
        targets = [
            n
            for n in declarations
            if n["return_type_id"] == VECTOR and n["ensures_graph"]
        ]
        need(len(targets) == 1 and len(targets[0]["params"]) == 1)
        target = targets[0]
        limit, sort, copy = profile(nodes, target)
        used = {target["id"], copy}
        rows = []
        if graph["entrypoint"] is not None:
            entry = nodes[graph["entrypoint"]]
            rows.append(entry_row(entry))
            used.add(entry["id"])
        obligations, witness = [], None
        for length in range(limit + 1):
            status, witness = check_length(nodes, target, length, sort, used)
            if status == "solver_unknown":
                return dict(report, reason="solver_unknown")
            obligations.append(dict(length=length, status=status))
            if witness is not None:
                break
        need(set(nodes) == used)
        if witness is None and not any(o["status"] == "proved" for o in obligations):
            return dict(report, reason="empty_domain")
    except ValueError as error:
        if not str(error).startswith("unsupported "):
            raise
        return dict(report, reason=str(error))
    status = "refuted" if witness else "proved"
    if witness:
        obligations[-1]["replay"] = list_replay.replay(
            compiler, binary, data, nodes, target, *witness
        )
    rows.insert(0, dict(id=target["id"], status=status, obligations=obligations))
    return dict(
        report,
        status=status,
        functions=rows,
        expanded=sorted(used.difference(r["id"] for r in rows)),
        scope=dict(
            input="Vec<i64>",
            max_length=limit,
            sort=sort,
            model="signed_i64_sorted_permutation" if sort else "copy",
        ),
    )
