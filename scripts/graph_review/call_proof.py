"""Obligations over an expanded checked call tree, in execution order."""

from itertools import islice, product

import z3

from body_proof import _check
import call_terms

MAX_FINITE_INPUTS = 64
MAX_CANDIDATES = 512
MAX_QUERY_NODES = 8192
I64_MIN, I64_MAX = -(1 << 63), (1 << 63) - 1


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


def query_literals(query, args):
    """Return signed 64-bit literals, or None unless args close the query."""
    allowed = {arg.get_id() for arg in args}
    pending, seen, literals = [query], set(), set()
    while pending:
        term = pending.pop()
        if term.get_id() in seen:
            continue
        seen.add(term.get_id())
        if (
            len(seen) > MAX_QUERY_NODES
            or not z3.is_app(term)
            or not (z3.is_bool(term) or z3.is_bv(term))
            or (
                term.decl().kind() == z3.Z3_OP_UNINTERPRETED
                and term.get_id() not in allowed
            )
        ):
            return None
        if z3.is_bv_value(term) and term.size() == 64:
            literals.add(term.as_signed_long())
        pending.extend(term.children())
    return literals


def finite_inputs(assumptions, args):
    """List every input allowed by literal bounds, or None if there are too many.

    Only comparisons that are top-level conjuncts of an assumption count. Each
    follows from the assumptions, so an input outside these bounds is excluded.
    """
    bounds = {arg.get_id(): [I64_MIN, I64_MAX] for arg in args if z3.is_bv(arg)}
    flip = {
        z3.Z3_OP_SLEQ: z3.Z3_OP_SGEQ,
        z3.Z3_OP_SGEQ: z3.Z3_OP_SLEQ,
        z3.Z3_OP_SLT: z3.Z3_OP_SGT,
        z3.Z3_OP_SGT: z3.Z3_OP_SLT,
        z3.Z3_OP_EQ: z3.Z3_OP_EQ,
    }
    pending, seen = list(assumptions), set()
    while pending:
        term = pending.pop()
        if term.get_id() in seen:
            continue
        seen.add(term.get_id())
        if len(seen) > MAX_QUERY_NODES:
            return None
        if z3.is_and(term):
            pending.extend(term.children())
            continue
        kind = term.decl().kind()
        if kind not in flip or term.num_args() != 2:
            continue
        left, right = term.arg(0), term.arg(1)
        if z3.is_bv_value(left):
            left, right, kind = right, left, flip[kind]
        if left.get_id() not in bounds or not z3.is_bv_value(right):
            continue
        n, bound = right.as_signed_long(), bounds[left.get_id()]
        if kind in (z3.Z3_OP_SGEQ, z3.Z3_OP_SGT, z3.Z3_OP_EQ):
            bound[0] = max(bound[0], n + (kind == z3.Z3_OP_SGT))
        if kind in (z3.Z3_OP_SLEQ, z3.Z3_OP_SLT, z3.Z3_OP_EQ):
            bound[1] = min(bound[1], n - (kind == z3.Z3_OP_SLT))
    pools, total = [], 1
    for arg in args:
        if z3.is_bool(arg):
            pool = (False, True)
        else:
            low, high = bounds[arg.get_id()]
            # The domain was satisfiable. Never prove anything from no inputs.
            if not 0 <= high - low < MAX_FINITE_INPUTS:
                return None
            pool = range(low, high + 1)
        total *= len(pool)
        if total > MAX_FINITE_INPUTS:
            return None
        pools.append(pool)
    return list(product(*pools))


def search_inputs(assumptions, query, args):
    """Decide an unknown query by evaluation: (state, witness, inputs checked).

    "unsat" requires every input of a finite domain to evaluate to false.
    Otherwise literals of the query supply candidates, which can only refute.
    """
    unknown = "unknown", None, 0
    if not 1 <= len(args) <= 4:
        return unknown
    try:
        if not all(
            z3.is_const(arg)
            and arg.decl().kind() == z3.Z3_OP_UNINTERPRETED
            and (z3.is_bool(arg) or (z3.is_bv(arg) and arg.size() == 64))
            # Unsigned parameters carry this suffix and need other bounds.
            and not str(arg).endswith("u")
            for arg in args
        ):
            return unknown
        # No bound outside the actual query may narrow a proof.
        if len(query) != len(assumptions) + 1 or any(
            not z3.eq(premise, term) for premise, term in zip(assumptions, query)
        ):
            return unknown
        whole = z3.And(*query)
        literals = query_literals(whole, args)
        if literals is None:
            return unknown
        inputs = finite_inputs(assumptions, args)
        complete = inputs is not None
        if not complete:
            numbers = sorted(literals | {0, 1, -1}, key=lambda n: (abs(n), n < 0))
            pools = [(False, True) if z3.is_bool(arg) else numbers for arg in args]
            inputs = islice(product(*pools), MAX_CANDIDATES)
        checked = 0
        for values in inputs:
            checked += 1
            pairs = [
                (arg, z3.BoolVal(v) if z3.is_bool(arg) else z3.BitVecVal(v, 64))
                for arg, v in zip(args, values)
            ]
            ground = z3.simplify(z3.substitute(whole, *pairs))
            if z3.is_true(ground):
                return "sat", [str(v).lower() for v in values], checked
            if not z3.is_false(ground):
                complete = False
        return "unsat" if complete else "unknown", None, checked
    except (z3.Z3Exception, TypeError, ValueError):
        return unknown


def prove(
    nodes,
    root,
    *,
    lower=call_terms.lower,
    reuse_domain=False,
    retry_ensures=False,
    retry_body=False,
    evaluate_inputs=False,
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
        if evaluate_inputs and state == "unknown" and phase in ("body", "ensures"):
            state, witness, checked = search_inputs(assumptions, query, terms.args)
            if state != "unknown":
                row["inputs_checked"] = checked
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
