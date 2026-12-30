"""Checked loop summaries for acyclic scalar contracts on module graphs."""

import z3

import body_proof
import body_terms
import call_terms
import fold_math
import fold_shape


def runtime_proof(indices, multiplier, modulus, increment=None):
    # The longest admitted execution bounds every unreduced step. Its
    # final coefficients apply only to that length, so omit them here.
    proof = fold_math.prove(fold_math.MAX_COUNT, multiplier, modulus, increment)
    if modulus > 1 << 32:
        raise ValueError("runtime fold modulus exceeds 32 bits")
    for field in ("count", "scale", "offset"):
        del proof[field]
    return dict(proof, **indices, count_min="0", count_max=str(fold_math.MAX_COUNT))


def runtime_residue(seed, steps, proof):
    modulus = int(proof["modulus"])
    factor = int(proof["multiplier"])
    fixed = int(proof["increment"]) if "increment" in proof else None
    steps = z3.simplify(steps)
    if z3.is_bv_value(steps) and steps.as_long() <= fold_math.MAX_COUNT:
        # A caller can supply a constant, including a previous call's result.
        return z3.simplify(
            residue(seed, fold_math.prove(steps.as_long(), factor, modulus, fixed))
        )

    # Read the selected powers largest first. When a block of length h
    # starts, larger blocks are spent, leaving exactly the low log2(h)+1
    # bits of the original counter. Reduce before multiplying so every
    # word holds at most (m-1)^2 + (m-1), including at m = 2^32.
    blocks = [fold_math.step(factor, modulus, fixed)]
    while blocks[-1][3] < fold_math.MAX_COUNT:
        blocks.append(fold_math.compose(blocks[-1], blocks[-1], modulus))

    def reduce(x):
        return (
            x & (modulus - 1) if modulus & (modulus - 1) == 0 else z3.URem(x, modulus)
        )

    value = reduce(seed)
    for a, b, c, h in reversed(blocks):
        remaining = steps & (2 * h - 1)
        offset = reduce(b * reduce(remaining) + c) if b else c
        value = z3.If((steps & h) != 0, reduce(a * value + offset), value)
    return value


def _domain(node, proof):
    # Prove containment on fresh arguments, independent of all callers.
    terms = body_terms.Lowerer()
    env = {}
    args = []
    for i, param in enumerate(node["params"]):
        args.append(z3.BitVec(f"arg{i}", 64))
        terms.binding(param, env, args[-1])
    predicates = node["requires_graph"]
    if not 0 < len(predicates) <= 8:
        return False
    assumptions = []
    for predicate in predicates:
        value, safe = terms.expr(predicate, env, "bool")
        assumptions.extend((safe, value))
    # The ordinary call prover still checks the safety of each predicate
    # in order and that the admitted domain is nonempty.
    inside = _bounds(args, proof)
    state, _ = body_proof._check([*assumptions, z3.Not(inside)], args)
    return state == "unsat"


def _bounds(args, proof):
    seed = args[proof.get("seed_index", 0)]
    inside = z3.And(seed >= 0, seed < int(proof["modulus"]))
    if "count_index" in proof:
        steps = args[proof["count_index"]]
        inside = z3.And(inside, steps >= 0, steps <= fold_math.MAX_COUNT)
    return inside


def summaries(graph, nodes):
    result = {}
    if graph.get("schema") != "semaprax.graph.v15":
        return result
    for key, node in sorted(nodes.items()):
        try:
            shape = fold_shape.extract_contracted(graph, key)
            prove = runtime_proof if isinstance(shape[0], dict) else fold_math.prove
            proof = prove(*shape)
            if _domain(node, proof):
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

    def comparison(self, op, a, b):
        # Both operands have already been lowered. Their safety conditions
        # stay with the caller, even if the comparison is constant.
        if op in ("<", "<=", ">", ">=") and (a in self.ranges or b in self.ranges):
            if op in (">", ">="):
                a, b = b, a
                op = "<" if op == ">" else "<="
            low, high = self.bounds(a)
            other_low, other_high = self.bounds(b)
            if high < other_low or (op == "<=" and high == other_low):
                return z3.BoolVal(True)
            if low > other_high or (op == "<" and low == other_high):
                return z3.BoolVal(False)
        return super().comparison(op, a, b)

    def expr(self, e, env, expected, depth=0):
        key = self.stack[-1]
        node = self.nodes[key]
        if key not in self.folds or e is not node["body"]:
            return super().expr(e, env, expected, depth)
        self.count += 1
        body_terms.require(self.count <= 512 and expected == "i64", "invalid fold")
        proof = self.folds[key]
        args = [env[param["id"]][1] for param in node["params"]]
        seed = args[proof.get("seed_index", 0)]
        modulus = int(proof["modulus"])
        if "count_index" in proof:
            value = runtime_residue(seed, args[proof["count_index"]], proof)
        else:
            value = residue(seed, proof)
        self.ranges[value] = (0, modulus - 1)
        # Recheck the interval on every instantiation. The independent
        # implication above ensures this cannot invent an execution fault.
        return value, _bounds(args, proof)


def lower(nodes, root, folds, *, allow_bitwise):
    try:
        return Lowerer(nodes, folds, allow_bitwise=allow_bitwise).function(root)
    except (KeyError, TypeError, IndexError, RecursionError, z3.Z3Exception) as error:
        raise ValueError("invalid fold graph") from error
