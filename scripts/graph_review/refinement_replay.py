"""Re-evaluate symbolic refinement witnesses on both checked graphs without Z3."""

import call_eval
from regression import require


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


def _failure(node, observation, phase):
    failure = observation["failure"]
    require(
        failure["phase"] == phase and failure["stack"] == [node["id"]],
        "unexpected failure of proved implementation",
    )
    index = failure["index"]
    site = dict(phase=phase, index=index, clause=node[phase + "_graph"][index]["id"])
    status = observation["outcome"]["status"]
    if status["class"] == "arithmetic":
        # The body proof established safe guards and a safe concrete return.
        # Only a different proposed answer can still trap in a postcondition.
        require(phase == "ensures", "precondition trap on a proved function")
        return dict(status="fault", code=status["code"], **site)
    require(
        status["class"] == "contract"
        and status["code"] == (1 if phase == "requires" else 2),
        "unexpected failure status",
    )
    return dict(status="rejected", **site)


def _side(node, args, value):
    root = node["id"]
    actual = call_eval.evaluate({root: node}, root, args)
    if actual["failure"] is not None:
        return dict(
            admitted=False, actual=None, check=_failure(node, actual, "requires")
        )

    check = dict(status="accepted", phase="requires")
    if value is not None:
        # A shallow, private graph copy replaces just the result-producing
        # expression. The original bindings and ordered guards stay intact.
        probe = dict(node, body=_literal(node["return_type_id"], value))
        alternate = call_eval.evaluate({root: probe}, root, args)
        check = (
            dict(status="accepted", phase="ensures")
            if alternate["failure"] is None
            else _failure(node, alternate, "ensures")
        )
    return dict(
        admitted=True, actual=str(actual["outcome"]["value"]).lower(), check=check
    )


def _signature(node):
    return node["id"], [p["type_id"] for p in node["params"]], node["return_type_id"]


def check(query, old_node, new_node):
    """Accept only a concrete witness for the named direction on the given graphs."""
    try:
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
        before, after = (_side(node, args, value) for node in (old_node, new_node))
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
