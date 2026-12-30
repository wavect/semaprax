"""Re-evaluate symbolic refinement witnesses on both checked graphs without Z3."""

import call_eval
from regression import require


def _evaluate(nodes, root, args, allow_bitwise, *, folds=None):
    require(folds is None or type(folds) is dict, "invalid fold summaries")
    if folds:
        require(allow_bitwise is True, "fold replay requires bitwise profile")
        import fold_replay

        worker = fold_replay.Evaluator(nodes, folds)
    else:
        worker = call_eval.BitwiseEvaluator(nodes) if allow_bitwise else None
    return call_eval.evaluate(nodes, root, args, worker=worker)


RESULT_QUERIES = (
    "added_result",
    "removed_result",
    "before_ambiguous",
    "after_ambiguous",
)
INPUT_QUERIES = ("lost_input", "gained_input", "shared_input", "changed_return")


def _literal(kind, value):
    """Use the evaluator's literal validation for an independent scalar result."""
    if kind == "bool":
        require(
            type(value) is str and value in ("true", "false"), "invalid bool witness"
        )
        return dict(
            kind="bool", type_id=kind, ownership_mode="value", value=value == "true"
        )
    require(kind == "i64" and type(value) is str, "invalid integer witness")
    return dict(kind="int", type_id=kind, ownership_mode="value", value=value)


def _failure(nodes, root, observation, phase):
    node = nodes[root]
    failure = observation["failure"]
    stack = failure["stack"]
    require(stack and stack[0] == root, "unexpected failure of proved implementation")
    if len(stack) == 1:
        require(
            failure["phase"] == phase, "unexpected failure of proved implementation"
        )
        index = failure["index"]
        clause = node[phase + "_graph"][index]["id"]
    else:
        require(phase == "ensures", "nested failure in a proved precondition")
        events = [
            e
            for e in observation["events"]
            if e["function"] == root
            and e["phase"] == phase
            and e["outcome"] == "aborted"
        ]
        require(len(events) == 1, "unexpected failure of proved implementation")
        clause = events[0]["clause"]
        matches = [i for i, c in enumerate(node[phase + "_graph"]) if c["id"] == clause]
        require(len(matches) == 1, "unknown or ambiguous aborted clause")
        index = matches[0]
    site = dict(phase=phase, index=index, clause=clause)
    if len(stack) > 1:
        responsible = nodes[failure["function"]]
        require(
            failure["phase"] in ("requires", "ensures", "body"),
            "unexpected failure of proved implementation",
        )
        inner = (
            None
            if failure["phase"] == "body"
            else responsible[failure["phase"] + "_graph"][failure["index"]]["id"]
        )
        site["failure"] = dict(failure, clause=inner)
    status = observation["outcome"]["status"]
    if status["domain_id"] == "semaprax.convert.v1":
        require(
            phase == "ensures"
            and status["class"] == "adapter"
            and status["code"] == 1
            and status["retryable"] is False,
            "unexpected shift failure",
        )
        return dict(status="fault", domain_id=status["domain_id"], code=1, **site)
    if status["class"] == "arithmetic":
        # The body proof established safe guards and a safe concrete return.
        # Only a different proposed answer can still trap in a postcondition.
        require(phase == "ensures", "precondition trap on a proved function")
        return dict(status="fault", code=status["code"], **site)
    require(
        status["class"] == "contract"
        and status["code"] == (1 if failure["phase"] == "requires" else 2),
        "unexpected failure status",
    )
    return dict(status="rejected", **site)


def side(nodes, root, args, value, *, allow_bitwise=False, folds=None):
    """Replay one witness against a complete normalized call graph."""
    node = nodes[root]
    actual = _evaluate(nodes, root, args, allow_bitwise, folds=folds)
    if actual["failure"] is not None:
        return dict(
            admitted=False, actual=None, check=_failure(nodes, root, actual, "requires")
        )

    check = dict(status="accepted", phase="requires")
    if value is not None:
        # A shallow, private graph copy replaces just the result-producing
        # expression. The original bindings and ordered guards stay intact.
        probe = dict(node, body=_literal(node["return_type_id"], value))
        probe_folds = (
            None
            if folds is None
            else {key: summary for key, summary in folds.items() if key != root}
        )
        alternate = _evaluate(
            {**nodes, root: probe}, root, args, allow_bitwise, folds=probe_folds
        )
        check = (
            dict(status="accepted", phase="ensures")
            if alternate["failure"] is None
            else _failure(nodes, root, alternate, "ensures")
        )
    return dict(
        admitted=True, actual=str(actual["outcome"]["value"]).lower(), check=check
    )


def _signature(node):
    return node["id"], [p["type_id"] for p in node["params"]], node["return_type_id"]


def check(query, old_node, new_node, *, allow_bitwise=False):
    """Accept only a concrete witness for the named direction on the given graphs."""
    try:
        return check_calls(
            query,
            {old_node["id"]: old_node},
            {new_node["id"]: new_node},
            old_node["id"],
            allow_bitwise=allow_bitwise,
        )
    except (AttributeError, KeyError, TypeError) as exc:
        raise ValueError("invalid refinement witness or graph") from exc


def check_calls(query, old_nodes, new_nodes, root, *, allow_bitwise=False, folds=None):
    """Replay a witness using the complete old and new call inventories."""
    try:
        require(
            folds is None
            or (
                type(folds) in (tuple, list)
                and len(folds) == 2
                and all(type(item) is dict for item in folds)
            ),
            "invalid fold summaries",
        )
        summaries = (None, None) if folds is None else folds
        old_node, new_node = old_nodes[root], new_nodes[root]
        name, args, value = query["name"], query["arguments"], query["value"]
        require(
            query["status"] == "sat" and name in INPUT_QUERIES + RESULT_QUERIES,
            "expected a satisfiable refinement query",
        )
        require(
            (name in RESULT_QUERIES) == (value is not None), "witness result mismatch"
        )
        require(
            _signature(old_node) == _signature(new_node), "witness signature mismatch"
        )
        before, after = (
            side(nodes, root, args, value, allow_bitwise=allow_bitwise, folds=summary)
            for nodes, summary in zip((old_nodes, new_nodes), summaries)
        )
        old, new = before["admitted"], after["admitted"]
        left = before["check"]["status"] == "accepted"
        right = after["check"]["status"] == "accepted"
        established = {
            "lost_input": old and not new,
            "gained_input": new and not old,
            "shared_input": old and new,
            "added_result": old and new and right and not left,
            "removed_result": old and new and left and not right,
            "before_ambiguous": old and left and before["actual"] != value,
            "after_ambiguous": new and right and after["actual"] != value,
            "changed_return": old and new and before["actual"] != after["actual"],
        }
        require(established[name], "refinement witness disagreement")
        return dict(before=before, after=after)
    except (AttributeError, IndexError, KeyError, RecursionError, TypeError) as exc:
        raise ValueError("invalid refinement witness or graph") from exc
