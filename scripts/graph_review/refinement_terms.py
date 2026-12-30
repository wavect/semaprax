"""Checked input and result predicates for comparing two scalar declarations."""

from dataclasses import dataclass

import z3

import body_proof
import body_terms

require = body_terms.require


@dataclass(frozen=True)
class Terms:
    args: list
    result: z3.ExprRef
    domain: z3.BoolRef
    permits: z3.BoolRef
    actual: z3.ExprRef
    safe: z3.BoolRef


def _symbol(name, kind):
    require(kind in ("bool", "i64"), "unsupported scalar")
    return z3.Bool(name) if kind == "bool" else z3.BitVec(name, 64)


def lower(node, *, allow_bitwise=False):
    """Align arguments by position. Keep the candidate answer free of the body."""
    return _lower(node, body_terms.Lowerer(allow_bitwise=allow_bitwise))


def lower_calls(nodes, root, *, allow_bitwise=False, folds=None):
    """Lower a root and its checked direct calls with shared resource limits."""
    import call_terms

    try:
        require(
            type(nodes) is dict and type(root) is str and root in nodes,
            "invalid functions",
        )
        if folds:
            import fold_contracts

            worker = fold_contracts.Lowerer(nodes, folds, allow_bitwise=allow_bitwise)
        else:
            worker = call_terms.Lowerer(nodes, allow_bitwise=allow_bitwise)
        worker.stack.append(root)
        return _lower(nodes[root], worker)
    except (KeyError, TypeError, IndexError, RecursionError, z3.Z3Exception) as exc:
        raise ValueError("invalid function graph") from exc


def _lower(node, worker):
    try:
        require(
            type(node) is dict
            and node.get("kind") == "function"
            and node.get("effects") == []
            and type(node.get("params")) is list
            and len(node["params"]) <= 4,
            "invalid function",
        )
        env, args = {}, []
        for i, binding in enumerate(node["params"]):
            arg = _symbol(f"x{i}", binding["type_id"])
            worker.binding(binding, env, arg)
            args.append(arg)

        def predicate(key):
            clauses = node[key]
            require(
                type(clauses) is list and len(clauses) <= body_proof.MAX_CLAUSES,
                "invalid clauses",
            )
            # Membership requires reaching the end of the ordered checks.
            # Each clause retains its own lazy evaluation safety conditions.
            admitted = z3.BoolVal(True)
            for clause in clauses:
                value, safe = worker.expr(clause, env, "bool")
                admitted = z3.And(admitted, safe, value)
            return admitted

        result = node["result"]
        kind = node["return_type_id"]
        require(
            result["id"] == node["result_id"] and result["type_id"] == kind,
            "invalid result",
        )
        answer = _symbol("answer", kind)
        domain = predicate("requires_graph")
        actual, safe = worker.expr(node["body"], env, kind)
        # Bind the result only after the body. Substituting into an already
        # lowered body proof would also replace equal subterms unrelated to r.
        worker.binding(result, env, answer)
        permits = predicate("ensures_graph")
        return Terms(args, answer, domain, permits, actual, safe)
    except (KeyError, TypeError, IndexError, RecursionError, z3.Z3Exception) as exc:
        raise ValueError("invalid function graph") from exc
