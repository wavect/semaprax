"""Inductive length and capacity checks for concrete standard-list calls."""

import z3

import body_proof
import body_terms
import call_eval
import list_law_induction
import list_law_replay
import list_law_shape
import review
from regression import require

ADAPTERS = {"std.list.map": "map", "std.list.filter": "filter"}


def expressions(value):
    stack = [value]
    while stack:
        item = stack.pop()
        if type(item) is list:
            stack.extend(reversed(item))
        elif type(item) is dict:
            if "kind" in item:
                yield item
            stack.extend(reversed(item.values()))


def inventory(graph, nodes, project):
    require(
        graph["view"] == {"kind": "module"} and not graph["permits"],
        "unsupported list law module",
    )
    instances = {
        n["instance"]: n
        for n in nodes.values()
        if n["kind"] == "function_instance" and n["template"] in ADAPTERS
    }
    require(instances, "unsupported missing list calls")
    targets = {
        (t["signature"], t["target"]) for t in graph.get("function_value_targets", [])
    }
    calls = {}
    seen = set()
    for caller in nodes.values():
        if caller["kind"] not in ("function", "function_instance"):
            continue
        for key in ("requires_graph", "body", "ensures_graph"):
            for expr in expressions(caller[key]):
                if expr["kind"] != "call_instance" or expr["template"] not in ADAPTERS:
                    continue
                instance = instances[expr["instance"]]
                require(
                    expr["template"] == instance["template"]
                    and expr["type_arguments"] == instance["type_arguments"]
                    and len(expr["args"]) == 2,
                    "unsupported list adapter call",
                )
                ref = expr["args"][1]
                require(
                    ref["kind"] == "function_reference"
                    and (ref["type_id"], ref["target"]) in targets,
                    "unsupported computed list callback",
                )
                seen.add(expr["instance"])
                calls.setdefault((expr["instance"], ref["target"]), []).append(
                    dict(caller=caller["id"], site=expr["id"])
                )
                require(len(calls) <= 32, "unsupported list callback count")
    require(seen == set(instances), "unsupported unbound list instance")
    if project is not None:
        declared = {i["instance_id"]: i for i in project["instances"]}
        require(
            project["scope"] == "list_law_calls"
            and len(declared) == len(project["instances"])
            and set(declared) == set(instances),
            "locked list call inventory mismatch",
        )
        for key, row in declared.items():
            require(
                row["entry"] is True
                and row["template_id"] == instances[key]["template"]
                and row["type_arguments"] == ["i64"]
                and not row["effects"]
                and row["callback_targets"]
                == [
                    dict(
                        root="entry",
                        bindings=[
                            dict(
                                argument=1,
                                target=target,
                                target_kind="function",
                                resolution="exact",
                                reason=None,
                                producers=[],
                            )
                        ],
                    )
                    for target in sorted(t for k, t in calls if k == key)
                ],
                "locked list callback inventory mismatch",
            )
    return [
        (instances[k], nodes[target], sites) for (k, target), sites in calls.items()
    ]


def prove_call(compiler, binary, data, nodes, instance, callback, sites):
    template = nodes[instance["template"]]
    op = ADAPTERS[template["id"]]
    require(
        template["kind"] == "function_template"
        and not template["effects"]
        and all(
            n["persistent"] and n["identity_origin"] == "explicit"
            for n in (template, callback)
        ),
        "unsupported list identity",
    )
    pushes = list_law_shape.inspect_adapter(instance, op)
    invokes = [e for e in expressions(instance["body"]) if e["kind"] == "invoke"]
    require(
        len(invokes) == 1
        and callback["id"] in invokes[0]["candidate_targets"]
        and callback["kind"] == "function"
        and not callback["effects"]
        and len(callback["params"]) == 1
        and callback["params"][0]["type_id"] == "i64"
        and callback["return_type_id"] == ("i64" if op == "map" else "bool")
        and not callback["requires_graph"]
        and not callback["ensures_graph"],
        "unsupported list callback",
    )
    try:
        terms = body_terms.lower(callback)
    except ValueError as exc:
        raise ValueError("unsupported list callback body") from exc
    result, safe = terms.body
    row = dict(
        id=sites[0]["site"],
        operation=op,
        template=template["id"],
        execution=instance["id"],
        instance=instance["instance"],
        adapter_digest=review.digest(review.encode(instance)),
        callback=callback["id"],
        callback_digest=review.digest(review.encode(callback)),
        sites=sites,
        pushes=pushes,
        **list_law_induction.prove(op, pushes),
    )
    if row.get("reason") == "solver_unknown":
        return row

    def execute(value, expected):
        return list_law_replay.replay(
            compiler, binary, data, nodes, instance, callback, value, expected
        )

    state, args = body_proof._check([z3.Not(safe)], terms.args)
    if state == "unknown":
        return dict(row, status="incomplete", reason="solver_unknown")
    row["callback_safety"] = "total"
    if state == "sat":
        observed = call_eval.evaluate({callback["id"]: callback}, callback["id"], args)
        require(observed["outcome"]["kind"] == "failed", "callback safety mismatch")
        row["callback_safety"] = "can_fail"
        row["callback_fault"] = execute(int(args[0]), observed["outcome"])
    if row.get("reason") == "failed_induction":
        # A failed invariant is not a counterexample. Seek a reachable
        # singleton on which this very callback completes and accepts.
        state, args = body_proof._check(
            [safe, result if op == "filter" else z3.BoolVal(True)], terms.args
        )
        if state == "unknown":
            return dict(row, reason="solver_unknown")
        if state == "sat" and (op, pushes) in (("map", 0), ("filter", 2)):
            expected = (
                dict(kind="returned", value=0)
                if op == "map"
                else dict(
                    kind="failed",
                    status={
                        "schema": "semaprax.status.v1",
                        "class": "adapter",
                        "domain_id": "semaprax.vec.v1",
                        "code": 1,
                        "retryable": False,
                    },
                )
            )
            row.update(
                status="refuted",
                reason="length" if op == "map" else "capacity",
                replay=dict(
                    execute(int(args[0]), expected), phase="body", index=0, clause=op
                ),
            )
    return row


def analyze(compiler, data, raw, binary, project=None):
    graph = review.decode(raw)
    nodes = {n["id"]: n for n in graph["nodes"]}
    require(len(nodes) == len(graph["nodes"]), "duplicate graph identity")
    scope = dict(
        laws=["map_length", "filter_length_upper_bound", "index_and_capacity_safety"],
        normal_callback_returns_only=True,
        allocation_success_assumed=True,
        max_length=list_law_induction.MAX_LENGTH,
        whole_program_verified=False,
    )
    report = dict(
        engine="list_laws", functions=[], templates=[], scope=scope, status="incomplete"
    )
    try:
        calls = inventory(graph, nodes, project)
        rows = [prove_call(compiler, binary, data, nodes, *call) for call in calls]
    except ValueError as exc:
        if not str(exc).startswith("unsupported "):
            raise
        return dict(report, reason=str(exc))
    scope["laws"] = [
        name
        for name in scope["laws"]
        if not name.startswith(("map", "filter"))
        or any(name.startswith(r["operation"]) for r in rows)
    ]
    scope["callbacks_with_faults"] = sorted(
        {r["callback"] for r in rows if r.get("callback_safety") == "can_fail"}
    )
    status = next(
        v
        for v in ("refuted", "incomplete", "proved")
        if any(r["status"] == v for r in rows)
    )
    return dict(report, functions=rows, status=status)
