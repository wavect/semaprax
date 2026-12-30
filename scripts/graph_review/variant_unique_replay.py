"""Independently replay a proposed Copy-variant result without a solver."""

import call_eval


def require(condition):
    if not condition:
        raise ValueError("invalid or unaccepted variant witness")


def replay(profile, nodes, root, args, alternative):
    try:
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
            type(params) is list
            and type(args) is list
            and len(args) == len(params) <= 4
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

        # A fresh worker checks the original ordered preconditions and every
        # postcondition, with only the result binding replaced.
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
