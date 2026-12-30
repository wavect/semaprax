"""Checked loop summaries for acyclic scalar contracts on module graphs."""

import z3

import body_proof
import body_terms
import call_terms
import fold_math
import fold_shape


def _seed_domain(node, modulus):
    # Prove containment on a fresh symbolic argument, even if every
    # syntactic caller passes a literal. Do not assume a postcondition.
    terms = body_terms.Lowerer()
    (param,) = node["params"]
    seed = z3.BitVec("seed", 64)
    env = {}
    terms.binding(param, env, seed)
    predicates = node["requires_graph"]
    if not 0 < len(predicates) <= 8:
        return False
    assumptions = []
    for predicate in predicates:
        value, safe = terms.expr(predicate, env, "bool")
        assumptions.extend((safe, value))
    # The ordinary call prover still checks the safety of each predicate
    # in order and that the admitted domain is nonempty.
    outside = z3.Or(seed < 0, seed >= modulus)
    state, _ = body_proof._check([*assumptions, outside], [seed])
    return state == "unsat"


def summaries(graph, nodes):
    result = {}
    if graph.get("schema") != "semaprax.graph.v15":
        return result
    for key, node in sorted(nodes.items()):
        try:
            count, multiplier, modulus = fold_shape.extract_contracted(graph, key)
            proof = fold_math.prove(count, multiplier, modulus)
            if _seed_domain(node, modulus):
                result[key] = proof
        except (ValueError, KeyError, TypeError, RecursionError, z3.Z3Exception):
            # Leave unsupported loops to the ordinary fail-closed lowerer.
            continue
    return result


def residue(seed, proof):
    # This multiplication belongs to the summary, not the source.
    # Both factors and the offset are below 2^63 on an admitted invocation.
    scale, offset, modulus = (int(proof[k]) for k in ("scale", "offset", "modulus"))
    if modulus & (modulus - 1) == 0:
        # The low bits are independent of any discarded high bits.
        return (seed * scale + offset) & (modulus - 1)
    wide = z3.ZeroExt(64, seed) * scale + offset
    return z3.Extract(63, 0, z3.URem(wide, modulus))


class Lowerer(call_terms.Lowerer):
    def __init__(self, nodes, folds, *, allow_bitwise):
        super().__init__(nodes, allow_bitwise=allow_bitwise)
        self.folds = folds

    def expr(self, e, env, expected, depth=0):
        key = self.stack[-1]
        node = self.nodes[key]
        if key not in self.folds or e is not node["body"]:
            return super().expr(e, env, expected, depth)
        self.count += 1
        body_terms.require(self.count <= 512 and expected == "i64", "invalid fold")
        proof = self.folds[key]
        seed = env[node["params"][0]["id"]][1]
        modulus = int(proof["modulus"])
        value = residue(seed, proof)
        self.ranges[value] = (0, modulus - 1)
        # Recheck the interval on every instantiation. The independent
        # implication above ensures this cannot invent an execution fault.
        return value, z3.And(seed >= 0, seed < modulus)


def lower(nodes, root, folds, *, allow_bitwise):
    try:
        return Lowerer(nodes, folds, allow_bitwise=allow_bitwise).function(root)
    except (KeyError, TypeError, IndexError, RecursionError, z3.Z3Exception) as error:
        raise ValueError("invalid fold graph") from error
