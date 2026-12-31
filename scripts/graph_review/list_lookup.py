"""Prove a borrowed list lookup by expanding its actual checked helper body."""

import z3

from list_contracts import VECTOR, BOUND, COMPARE, entry_row, solve
import list_replay
from regression import require, POST

SIGNATURE = [(VECTOR, "borrow"), ("usize", "value"), ("i64", "value")]


def need(ok):
    require(ok, "unsupported list lookup")


def profile(graph, nodes):
    need(
        graph["view"] == {"kind": "module"}
        and not graph["permits"]
        and all(
            n["kind"] == "function" or n.get("identity_origin") == "compiler_owned"
            for n in graph["nodes"]
        )
        and all(
            n["kind"] == "function"
            and not n["effects"]
            and n["persistent"]
            and n["identity_origin"] == "explicit"
            for n in nodes.values()
        )
    )
    entry = nodes[graph["entrypoint"]]
    selected = [n for n in nodes.values() if n is not entry and n["ensures_graph"]]
    need(len(selected) == 1 and len(nodes) == 3)
    target = selected[0]
    body = target["body"]
    need(
        body["kind"] == "block"
        and not body["statements"]
        and body["tail"]["kind"] == "call"
        and body["tail"]["callee"] in nodes
    )
    call = body["tail"]
    helper = nodes[call["callee"]]
    need(
        helper is not entry
        and helper is not target
        and not helper["requires_graph"]
        and not helper["ensures_graph"]
        and len(target["requires_graph"]) == 1
        and len(target["ensures_graph"]) == 1
    )
    for n in (target, helper):
        need(
            n["return_type_id"] == "i64"
            and [(p["type_id"], p["ownership_mode"]) for p in n["params"]] == SIGNATURE
        )
    # This profile inlines a single helper, with no reordered or computed arguments.
    need(
        len(call["args"]) == 3
        and all(
            a["kind"] == "place" and a["place"] == dict(root=p["id"], projections=[])
            for a, p in zip(call["args"], target["params"], strict=True)
        )
    )
    bound = target["requires_graph"][0]
    need(
        bound["kind"] == "binary"
        and bound["op"] == "<="
        and bound["right"]["kind"] == "usize"
        and bound["left"]["kind"] == "call"
        and bound["left"]["callee"] == "core.vec.len"
        and bound["left"]["args"][0]["kind"] == "place"
        and bound["left"]["args"][0]["place"] == call["args"][0]["place"]
    )
    limit = int(bound["right"]["value"])
    need(0 <= limit <= BOUND)
    return entry_row(entry), target, helper, limit


def evaluate(root, env):
    # Only a vector access can fail in this subset. Record the exact path
    # condition of every access, including those in the postcondition.
    bounds = []
    budget = 256

    def visit(e, path, depth):
        nonlocal budget
        budget -= 1
        need(budget >= 0 and depth < 48)
        kind = e["kind"]

        def child(value, guard=path):
            return visit(value, guard, depth + 1)

        if kind == "block":
            need(not e["statements"])
            return child(e["tail"])
        if kind == "place":
            need(not e["place"]["projections"] and e["place"]["root"] in env)
            return env[e["place"]["root"]]
        if kind in ("int", "usize"):
            return z3.IntVal(int(e["value"]))
        if kind == "call":
            need(e["callee"] in ("core.vec.len", "core.vec.get"))
            values = child(e["args"][0])
            need(type(values) is list)
            if e["callee"] == "core.vec.len":
                return z3.IntVal(len(values))
            index = child(e["args"][1])
            bounds.append(z3.Implies(path, z3.And(0 <= index, index < len(values))))
            selected = z3.IntVal(0)
            for i, item in enumerate(values):
                selected = z3.If(index == i, item, selected)
            return selected
        if kind == "if":
            guard = child(e["condition"])
            return z3.If(
                guard,
                child(e["then"], z3.And(path, guard)),
                child(e["else"], z3.And(path, z3.Not(guard))),
            )
        need(
            kind == "binary"
            and e["op"] in COMPARE
            and e["left"]["type_id"] in ("i64", "usize")
        )
        return COMPARE[e["op"]](child(e["left"]), child(e["right"]))

    value = visit(root, z3.BoolVal(True), 0)
    return value, z3.And(*bounds)


def check_size(target, helper, size):
    elements = [z3.Int(f"element{i}") for i in range(size)]
    index, fallback = z3.Ints("index fallback")
    constraints = [z3.And(-(1 << 63) <= x, x < 1 << 63) for x in [*elements, fallback]]
    constraints.extend([index >= 0, index < 1 << 64])

    def bindings(node):
        return {
            p["id"]: v
            for p, v in zip(node["params"], [elements, index, fallback], strict=True)
        }

    value, body_safe = evaluate(helper["body"], bindings(helper))
    env = bindings(target)
    env[target["result_id"]] = value
    clause = target["ensures_graph"][0]
    passed, contract_safe = evaluate(clause, env)
    state, model = solve(
        [*constraints, z3.Not(z3.And(body_safe, contract_safe, passed))]
    )
    require(state != z3.unknown, "solver_unknown")
    if state == z3.unsat:
        return None

    def concrete(expr):
        return model.eval(expr, model_completion=True)

    site = dict(function=target["id"], phase="ensures", clause=clause["id"])
    events = [
        dict(
            function=target["id"],
            phase="requires",
            clause=target["requires_graph"][0]["id"],
            outcome="passed",
        )
    ]
    if z3.is_false(concrete(body_safe)):
        failure = dict(function=helper["id"], phase="body", clause=None)
    elif z3.is_false(concrete(contract_safe)):
        events.append(dict(site, outcome="aborted"))
        failure = site
    else:
        events.append(dict(site, outcome="failed"))
        failure = dict(site, status=POST["status"])
    if "status" not in failure:
        failure["status"] = dict(
            POST["status"], domain_id="semaprax.vec.v1", **{"class": "adapter"}
        )
    return (
        [concrete(x).as_long() for x in elements],
        failure,
        events,
        (concrete(index).as_long(), concrete(fallback).as_long()),
    )


def analyze(compiler, data, binary, graph, declarations):
    nodes = {n["id"]: n for n in declarations}
    report = dict(
        engine="list_lookup",
        status="incomplete",
        templates=[],
        functions=[dict(id=k, status="incomplete") for k in nodes],
    )
    try:
        need(len(nodes) == len(declarations) and graph["entrypoint"] in nodes)
        entry, target, helper, limit = profile(graph, nodes)
        obligations = []
        for length in range(limit + 1):
            witness = check_size(target, helper, length)
            obligations.append(
                dict(length=length, status="refuted" if witness else "proved")
            )
            if witness:
                break
    except ValueError as error:
        if str(error).startswith("unsupported list") or str(error) == "solver_unknown":
            return dict(report, reason=str(error))
        raise
    if witness:
        obligations[-1]["replay"] = list_replay.replay(
            compiler, binary, data, nodes, target, *witness
        )
    status = "refuted" if witness else "proved"
    return dict(
        report,
        status=status,
        expanded=[helper["id"]],
        scope=dict(
            input="borrow Vec<i64>", max_length=limit, index="usize", fallback="i64"
        ),
        functions=[
            dict(id=target["id"], status=status, obligations=obligations),
            entry,
        ],
    )
