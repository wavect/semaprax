"""Evaluate ordered clauses on a checked graph with a caller-supplied result."""

from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "graph_review"))
import call_eval  # noqa: E402
import guided_evidence  # noqa: E402


def admit(nodes, function, args):
    """Check only the root preconditions, including any calls they make."""
    return _check(nodes, function, args, "requires", None)


def assess(nodes, function, args, value):
    """Check only postconditions. The caller establishes input admission."""
    return _check(nodes, function, args, "ensures", value)


def _scalar(binding, text):
    if type(text) is not str or len(text) > 20:
        raise ValueError("invalid scalar")
    kind = binding["type_id"]
    number = guided_evidence.scalar(kind, text)
    return bool(number) if kind == "bool" else number


def _check(nodes, function, args, phase, value):
    try:
        node = nodes[function]
        params = node["params"]
        clauses = node[phase + "_graph"]
        if (
            type(function) is not str
            or not function
            or node["id"] != function
            or node["kind"] != "function"
            or node["effects"] != []
            or type(params) is not list
            or type(args) is not list
            or not 1 <= len(params) == len(args) <= 8
            or type(clauses) is not list
            or len(clauses) > 32
            or (phase == "ensures" and not clauses)
        ):
            raise ValueError("invalid predicate frame")
        ids = [clause["id"] for clause in clauses]
        if any(type(key) is not str or not key for key in ids) or len(set(ids)) != len(
            ids
        ):
            raise ValueError("invalid clause identity")

        worker = call_eval.Evaluator(nodes)
        env = {}
        for param, arg in zip(params, args, strict=True):
            worker.bind(env, param, _scalar(param, arg))
        if phase == "ensures":
            result = node["result"]
            if (
                result["id"] != node["result_id"]
                or result["type_id"] != node["return_type_id"]
            ):
                raise ValueError("invalid result binding")
            worker.bind(env, result, _scalar(result, value))

        # Seed the stack so a call back into this root cannot run its body.
        # All clauses share the evaluator's step limit and lazy semantics.
        worker.stack.append(function)
        worker.phase = phase
        for index, clause in enumerate(clauses):
            worker.index = index
            answer = worker.expr(clause, env, "bool")
            if type(answer) is not bool:
                raise ValueError("invalid predicate result")
            if not answer:
                return dict(status="rejected", index=index, clause=ids[index])
        return dict(status="accepted")
    except call_eval.Fault as fault:
        # A failed helper contract did not itself falsify a root clause.
        reason = "nested_failure" if len(fault.failure["stack"]) > 1 else "arithmetic"
        return dict(status="inconclusive", reason=reason)
    except (
        ValueError,
        KeyError,
        TypeError,
        IndexError,
        AttributeError,
        RecursionError,
    ):
        return dict(status="inconclusive", reason="unsupported_or_invalid")
