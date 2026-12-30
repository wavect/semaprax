"""Independently replay a proposed Copy-variant result without a solver."""

import call_eval


def require(condition):
    if not condition:
        raise ValueError("invalid or unaccepted variant witness")


def _declaration(profile, nodes, root, args):
    require(type(nodes) is dict and type(root) is str and root in nodes)
    node = nodes[root]
    require(
        type(node) is dict
        and node.get("kind") == "function"
        and node.get("effects") == []
    )
    params = node["params"]
    result = node["result"]
    result_type = node["return_type_id"]
    require(
        type(params) is list and type(args) is list and len(args) == len(params) <= 4
    )
    require(
        result_type in profile.types
        and type(result) is dict
        and result.get("id") == node["result_id"]
        and result.get("type_id") == result_type
        and result.get("ownership_mode") == "value"
    )
    for key in ("requires_graph", "ensures_graph"):
        require(type(node[key]) is list and len(node[key]) <= 8)

    return node


def _accept(profile, nodes, root, values, proposed):
    node = nodes[root]
    params, result = node["params"], node["result"]
    checker = profile.worker(nodes)
    checker.tick()
    checker.stack.append(root)
    try:
        env = {}
        for param, value in zip(params, values):
            checker.bind(env, param, value)
        checker.phase = "requires"
        for index, clause in enumerate(node["requires_graph"]):
            checker.index = index
            require(type(clause.get("id")) is str and bool(clause["id"]))
            require(checker.expr(clause, env, "bool") is True)
        checker.bind(env, result, proposed)
        checker.phase = "ensures"
        for index, clause in enumerate(node["ensures_graph"]):
            checker.index = index
            require(type(clause.get("id")) is str and bool(clause["id"]))
            require(checker.expr(clause, env, "bool") is True)
    finally:
        checker.stack.pop()


def _check_calls(profile, clauses):
    # Reject user calls even in lazy or unmatched branches. Concrete replay
    # sees only the chosen path, while induction requires call-free contracts.
    pending = list(clauses)
    remaining = 200_000  # Same traversal budget as call_inventory.
    while pending:
        require(remaining > 0)
        remaining -= 1
        item = pending.pop()
        if type(item) is list:
            pending.extend(item)
        elif type(item) is dict:
            require(item.get("kind") != "call_instance")
            if item.get("kind") == "call":
                key = item["callee"]
                require(profile.allow_bitwise and key in call_eval.BITWISE)
                operands = item["args"]
                require(
                    type(operands) is list
                    and len(operands) == call_eval.BITWISE_ARITY[key]
                )
                require(type(item["id"]) is str and item["id"])
                for term in [item, *operands]:
                    require(
                        term["type_id"] == "i64" and term["ownership_mode"] == "value"
                    )
            pending.extend(item.values())


def replay_pair(profile, nodes, root, args, answers):
    """Check two distinct permitted answers without executing a recursive body."""
    try:
        node = _declaration(profile, nodes, root, args)
        require(type(answers) is list and len(answers) == 2)
        _check_calls(profile, [node["requires_graph"], node["ensures_graph"]])
        worker = profile.worker(nodes)
        values = [
            worker.argument(p["type_id"], arg) for p, arg in zip(node["params"], args)
        ]
        first, second = [
            worker.argument(node["return_type_id"], answer) for answer in answers
        ]
        require(first != second)
        for proposed in (first, second):
            _accept(profile, nodes, root, values, proposed)
    except (
        call_eval.Fault,
        call_eval.RecursionLimit,
        KeyError,
        TypeError,
        AttributeError,
        IndexError,
        RecursionError,
    ) as error:
        raise ValueError("invalid or unaccepted variant witness") from error


def replay(profile, nodes, root, args, alternative):
    try:
        node = _declaration(profile, nodes, root, args)
        params, result_type = node["params"], node["return_type_id"]
        worker = profile.worker(nodes)
        values = [worker.argument(p["type_id"], arg) for p, arg in zip(params, args)]
        proposed = worker.argument(result_type, alternative)
        actual = worker.call(root, values)
        require(worker.typed(actual, result_type) and actual != proposed)

        owner, cases = profile.types[result_type]
        actual_wire = {
            "variant": owner,
            "case": actual.tag,
            "fields": {
                field: str(actual.fields[field]).lower() for field in cases[actual.tag]
            },
        }
        require(worker.argument(result_type, actual_wire) == actual)

        _accept(profile, nodes, root, values, proposed)
        return actual_wire
    except (
        call_eval.Fault,
        call_eval.RecursionLimit,
        KeyError,
        TypeError,
        AttributeError,
        IndexError,
        RecursionError,
    ) as error:
        raise ValueError("invalid or unaccepted variant witness") from error
