"""Bounded solver-generated inputs satisfying every ordered safe precondition."""

import z3
import body_proof
import body_terms

LIMIT = 16
BOUNDARIES = (body_terms.LO, -1, 0, 1, body_terms.HI)


def generate(node):
    try:
        terms = body_terms.lower(node)
        if len(terms.pre) > body_proof.MAX_CLAUSES:
            raise ValueError("clause limit")
    except (ValueError, TypeError, KeyError, AttributeError, z3.Z3Exception):
        return {"status": "unsupported", "inputs": []}
    assumptions = [part for value, safe in terms.pre for part in (safe, value)]
    state, witness = body_proof._check(assumptions, terms.args)
    if state != "sat":
        return {"status": "empty" if state == "unsat" else "unknown", "inputs": []}
    inputs = [witness]
    unknown = False
    for arg in terms.args:
        values = (False, True) if z3.is_bool(arg) else BOUNDARIES
        for value in values:
            state, witness = body_proof._check(assumptions + [arg == value], terms.args)
            if state == "unknown":
                unknown = True
            elif state == "sat" and witness not in inputs:
                inputs.append(witness)
            if len(inputs) >= LIMIT:
                break
        if len(inputs) >= LIMIT:
            break
    return {"status": "unknown" if unknown else "generated", "inputs": inputs}
