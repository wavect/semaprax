"""Check pure binary64 leaf contracts, including nonfinite inputs and results."""

import z3

import body_proof
import float_replay
from float_terms import term
from list_contracts import entry_row
from regression import require


def solve(conditions):
    solver = z3.SolverFor("QF_FP")
    solver.set(timeout=body_proof.TIMEOUT_MS, rlimit=1_000_000, random_seed=0)
    solver.add(*conditions)
    state = solver.check()
    require(state != z3.unknown, "solver_unknown")
    return solver.model() if state == z3.sat else None


def witness(model, value):
    # IEEE equality identifies +0 with -0, but a later division observes
    # their signs. Only NaN payload and sign are outside this model.
    if z3.is_true(model.eval(z3.fpIsNaN(value), model_completion=True)):
        return "nan"
    bits = model.eval(z3.fpToIEEEBV(value), model_completion=True)
    require(z3.is_bv_value(bits), "unsupported floating witness")
    return f"{bits.as_long():016x}"


def check(node):
    params = node["params"]
    require(
        1 <= len(params) <= 4
        and all(
            p["type_id"] == "f64" and p["ownership_mode"] == "value" for p in params
        )
        and node["return_type_id"] in ("f64", "bool")
        and len(node["requires_graph"]) <= body_proof.MAX_CLAUSES
        and 1 <= len(node["ensures_graph"]) <= body_proof.MAX_CLAUSES,
        "unsupported float signature",
    )
    inputs = [z3.FP(f"x{i}", z3.Float64()) for i in range(len(params))]
    env = {p["id"]: v for p, v in zip(params, inputs, strict=True)}
    require(
        len(env) == len(params) and node["result_id"] not in env,
        "unsupported float binding",
    )
    pre = [term(e, env) for e in node["requires_graph"]]
    env[node["result_id"]] = term(node["body"], env)
    post = [term(e, env) for e in node["ensures_graph"]]
    require(all(z3.is_bool(e) for e in pre + post), "unsupported float clause")
    # All admitted expressions are total. Only checked postconditions
    # generate failures, in source order after the root preconditions.
    model = solve([*pre, z3.Not(z3.And(*post))])
    if model is not None:
        index = next(
            i
            for i, e in enumerate(post)
            if z3.is_false(model.eval(e, model_completion=True))
        )
        return [witness(model, x) for x in inputs], index
    require(not pre or solve(pre) is not None, "empty_domain")
    return None


def analyze(compiler, data, binary, graph, declarations):
    nodes = {n["id"]: n for n in declarations}
    report = dict(
        engine="float_contracts",
        status="incomplete",
        templates=[],
        functions=[dict(id=k, status="incomplete") for k in nodes],
        scope=dict(
            format="IEEE-754 binary64",
            rounding="nearest_ties_even",
            subnormals="gradual",
            inputs="all_binary64",
            nan="class_only",
            witness="hex_bits_or_nan",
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
        result = check(target)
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
        args, index = result
        obligation.update(
            clause_index=index,
            phase="ensures",
            replay=float_replay.replay(
                compiler, binary, data, nodes, target["id"], args, index
            ),
        )
    rows.insert(0, dict(id=target["id"], status=status, obligations=[obligation]))
    return dict(report, status=status, functions=rows)
