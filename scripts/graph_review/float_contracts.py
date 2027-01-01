"""Check scalar IEEE leaf contracts, including nonfinite inputs and results."""

import z3

import body_proof
import float_replay
from float_terms import term
from list_contracts import entry_row
from regression import require


def solve(conditions):
    solver = z3.SolverFor("QF_FPBV")
    solver.set(timeout=body_proof.TIMEOUT_MS, rlimit=1_000_000, random_seed=0)
    solver.add(*conditions)
    state = solver.check()
    require(state != z3.unknown, "solver_unknown")
    return solver.model() if state == z3.sat else None


def witness(model, value):
    if z3.is_bv(value):
        return str(model.eval(value, model_completion=True).as_signed_long())
    # IEEE equality identifies +0 with -0, but a later division observes
    # their signs. Only NaN payload and sign are outside this model.
    if z3.is_true(model.eval(z3.fpIsNaN(value), model_completion=True)):
        return "nan"
    bits = model.eval(z3.fpToIEEEBV(value), model_completion=True)
    require(z3.is_bv_value(bits), "unsupported floating witness")
    return f"{bits.as_long():0{bits.size() // 4}x}"


def check(node, scope):
    params = node["params"]
    types = [p["type_id"] for p in params]
    width = 32 if "f32" in types else 64
    allowed = ("f32",) if width == 32 else ("f64", "i64")
    require(
        1 <= len(params) <= 4
        and all(
            p["type_id"] in allowed and p["ownership_mode"] == "value" for p in params
        )
        and node["return_type_id"] in (*allowed, "bool")
        and len(node["requires_graph"]) <= body_proof.MAX_CLAUSES
        and 1 <= len(node["ensures_graph"]) <= body_proof.MAX_CLAUSES,
        "unsupported float signature",
    )
    scope.update(
        format=f"IEEE-754 binary{width}",
        inputs=types,
        domain="all_bit_patterns",
        result=node["return_type_id"],
    )
    if width == 64:
        scope["to_i64"] = "truncate_toward_zero_checked"
    sort = z3.Float32() if width == 32 else z3.Float64()
    inputs = [
        z3.BitVec(f"x{i}", 64) if ty == "i64" else z3.FP(f"x{i}", sort)
        for i, ty in enumerate(types)
    ]
    env = {p["id"]: v for p, v in zip(params, inputs, strict=True)}
    require(
        len(env) == len(params) and node["result_id"] not in env,
        "unsupported float binding",
    )
    path = []
    failures = []

    def evaluate(expr, phase, index):
        faults = []
        value = term(expr, env, width, faults)
        for condition, code in faults:
            require(len(failures) < 128, "unsupported float fault budget")
            failures.append((z3.And(*path, condition), phase, index, code))
            path.append(z3.Not(condition))
        if phase != "body":
            require(z3.is_bool(value), "unsupported float clause")
            if phase == "ensures":
                failures.append((z3.And(*path, z3.Not(value)), phase, index, None))
            path.append(value)
        return value

    for index, clause in enumerate(node["requires_graph"]):
        evaluate(clause, "requires", index)
    domain = list(path)
    env[node["result_id"]] = evaluate(node["body"], "body", 0)
    for index, clause in enumerate(node["ensures_graph"]):
        evaluate(clause, "ensures", index)
    model = solve([z3.Or(*[f[0] for f in failures])])
    if model is not None:
        _, phase, index, code = next(
            f for f in failures if z3.is_true(model.eval(f[0], model_completion=True))
        )
        return [witness(model, x) for x in inputs], phase, index, code
    require(not domain or solve(domain) is not None, "empty_domain")
    return None


def analyze(compiler, data, binary, graph, declarations):
    nodes = {n["id"]: n for n in declarations}
    report = dict(
        engine="float_contracts",
        status="incomplete",
        templates=[],
        functions=[dict(id=k, status="incomplete") for k in nodes],
        scope=dict(
            rounding="nearest_ties_even",
            subnormals="gradual",
            nan="class_only",
            witness="float_hex_bits_or_nan_integer_decimal",
        ),
    )
    try:
        require(
            graph["view"] == {"kind": "module"}
            and not graph["permits"]
            and len(nodes) == len(declarations) <= 2
            and all(
                n["kind"] == "function" or n.get("identity_origin") == "compiler_owned"
                for n in graph["nodes"]
            )
            and all(
                n["kind"] == "function"
                and not n["effects"]
                and n["persistent"]
                and n["identity_origin"] == "explicit"
                for n in declarations
            ),
            "unsupported float module",
        )
        targets = [n for n in declarations if n["id"] != graph["entrypoint"]]
        require(len(targets) == 1, "unsupported float inventory")
        target = targets[0]
        rows = []
        if graph["entrypoint"] is not None:
            rows.append(entry_row(nodes[graph["entrypoint"]]))
        result = check(target, report["scope"])
    except ValueError as error:
        if not str(error).startswith("unsupported ") and str(error) not in (
            "solver_unknown",
            "empty_domain",
        ):
            raise
        return dict(report, reason=str(error))
    status = "refuted" if result else "proved"
    obligation = dict(status=status)
    if result:
        args, phase, index, code = result
        obligation.update(
            clause_index=None if phase == "body" else index,
            phase=phase,
            replay=float_replay.replay(
                compiler,
                binary,
                data,
                nodes,
                target["id"],
                args,
                index,
                phase=phase,
                code=code,
            ),
        )
    rows.insert(0, dict(id=target["id"], status=status, obligations=[obligation]))
    return dict(report, status=status, functions=rows)
