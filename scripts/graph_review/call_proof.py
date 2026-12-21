"""Obligations over an expanded checked call tree, in execution order."""

import z3

from body_proof import _check
import call_terms


def core(assumptions, clauses, args):
    """Delete premises left to right. Never label an unknown subset minimal."""
    keep = list(range(len(clauses)))
    for index in range(len(clauses)):
        trial = [i for i in keep if i != index]
        state, _ = _check([assumptions[i] for i in trial], args)
        if state == "unknown":
            return None
        if state == "unsat":
            keep = trial
    return [dict(index=i, clause=clauses[i]["id"]) for i in keep]


def obligations(node):
    for phase in ("requires", "domain", "body", "ensures"):
        predicates = (
            node[phase + "_graph"] if phase in ("requires", "ensures") else [None]
        )
        for index, predicate in enumerate(predicates):
            yield dict(
                phase=phase,
                index=index,
                clause=predicate["id"] if predicate is not None else None,
                status="blocked",
                reason="earlier obligation",
                args=None,
            )


def prove(nodes, root, *, lower=call_terms.lower):
    node = nodes[root]
    rows = list(obligations(node))
    result = dict(id=root, status="incomplete", obligations=rows)
    try:
        terms = lower(nodes, root)
    except (ValueError, AttributeError, RecursionError, z3.Z3Exception):
        for row in rows:
            row.update(status="incomplete", reason="unsupported or expansion limit")
        return result

    assumptions = []
    for row in rows:
        phase, index = row["phase"], row["index"]
        if phase == "domain":
            state, witness = _check(assumptions, terms.args)
            if state == "sat":
                row.update(status="proved", reason="satisfiable", args=witness)
                continue
            row.update(status="incomplete", reason="solver unknown")
            if state == "unsat":
                row.update(
                    reason="empty domain",
                    core=core(assumptions, node["requires_graph"], terms.args),
                )
            return result
        if phase == "body":
            _, goal = terms.body
        elif phase == "requires":
            # A false root predicate excludes the input. Failure computing it
            # (including a nested contract failure) is a counterexample.
            value, goal = terms.pre[index]
        else:
            value, safe = terms.post[index]
            goal = z3.And(safe, value)
        state, witness = _check(assumptions + [z3.Not(goal)], terms.args)
        if (
            phase == "body"
            and state == "sat"
            and terms.preferred_body_inputs is not None
        ):
            # Only replace an existing witness. Failure to find a preferred
            # one can never turn an exhausted execution into a proof.
            alt, candidate = _check(
                assumptions + [z3.Not(goal), terms.preferred_body_inputs], terms.args
            )
            if alt == "sat":
                witness = candidate
        if state == "unknown":
            row.update(status="incomplete", reason="solver unknown")
            return result
        if state == "sat":
            row.update(status="refuted", reason="execution failure", args=witness)
            result["status"] = "refuted"
            return result
        row.update(status="proved", reason="holds" if phase == "ensures" else "safe")
        assumptions.append(z3.And(goal, value) if phase == "requires" else goal)
    if terms.post:
        result["status"] = "proved"
    else:
        result["reason"] = "no guarantee"
    return result
