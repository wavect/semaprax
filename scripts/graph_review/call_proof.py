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


def fails_at_domain_input(query, args, inputs):
    """Check one known input. A negative answer cannot discharge an obligation."""
    if type(inputs) is not list or len(inputs) != len(args) or len(args) > 4:
        return False
    try:
        pairs = []
        for arg, text in zip(args, inputs):
            if (
                type(text) is not str
                or not z3.is_const(arg)
                or arg.decl().kind() != z3.Z3_OP_UNINTERPRETED
            ):
                return False
            if z3.is_bool(arg) and text in ("true", "false"):
                value = z3.BoolVal(text == "true")
            elif z3.is_bv(arg) and arg.size() == 64 and 0 < len(text) <= 20:
                n = int(text)
                if str(n) != text or not -(1 << 63) <= n < 1 << 63:
                    return False
                value = z3.BitVecVal(n, 64)
            else:
                return False
            pairs.append((arg, value))
        # Substitute into the *entire* failing query. Only concrete Boolean
        # and bitvector expressions from the checked scalar lowerer qualify.
        ground = z3.substitute(z3.And(*query), *pairs)
        pending = [ground]
        seen = set()
        while pending:
            term = pending.pop()
            if term.get_id() in seen:
                continue
            seen.add(term.get_id())
            if (
                len(seen) > 8192
                or not z3.is_app(term)
                or term.decl().kind() == z3.Z3_OP_UNINTERPRETED
                or not (z3.is_bool(term) or z3.is_bv(term))
            ):
                return False
            pending.extend(term.children())
        return z3.is_true(z3.simplify(ground))
    except (z3.Z3Exception, TypeError, ValueError):
        return False


def prove(
    nodes,
    root,
    *,
    lower=call_terms.lower,
    reuse_domain=False,
    retry_ensures=False,
    retry_body=False,
):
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
    domain_input = None
    for row in rows:
        phase, index = row["phase"], row["index"]
        if phase == "domain":
            state, witness = _check(assumptions, terms.args)
            if state == "sat":
                domain_input = witness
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
        query = assumptions + [z3.Not(goal)]
        state, witness = _check(query, terms.args)
        if (
            reuse_domain
            and state == "unknown"
            and phase in ("body", "ensures")
            and fails_at_domain_input(query, terms.args, domain_input)
        ):
            # Like an ordinary model, this still requires concrete replay.
            state, witness = "sat", domain_input
        if state == "unknown" and (
            (retry_ensures and phase == "ensures") or (retry_body and phase == "body")
        ):
            # Use the same assumptions, lazy operand safety and full goal.
            state, witness = _check(query, terms.args, direct_smt=True)
            # P implies (A and B) iff P implies A and P implies B.
            # Split only the outer conjunction. Never pull a check out
            # of its guard, or assume the preceding parts succeeded.
            if (
                state == "unknown"
                and phase == "body"
                and z3.is_and(goal)
                and 2 <= goal.num_args() <= 32
            ):
                row["safety_parts"] = goal.num_args()
                for part, term in enumerate(goal.children()):
                    state, witness = _check(
                        assumptions + [z3.Not(term)], terms.args, direct_smt=True
                    )
                    if state != "unsat":
                        row["stopped_at_part"] = part
                        break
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
