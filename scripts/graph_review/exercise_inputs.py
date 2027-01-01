"""Select bounded concrete inputs from a successfully proved scalar domain."""

import itertools

import z3

from regression import require


_I64 = ("0", "1", "-1", str(-(1 << 63)), str((1 << 63) - 1))
_BOOL = ("false", "true")


def select(terms, limit, domain_witness, *, draws=None):
    """Return deterministic cases from the proved domain.

    This is sample selection, not a proof or an execution receipt. A caller
    must first prove the same lowered function and independently replay cases.
    """
    require(type(limit) is int and 0 <= limit <= 16, "invalid exercise case limit")
    if limit == 0:
        return []
    args = terms.args
    require(type(args) is list and len(args) <= 4, "invalid exercise arguments")
    kinds = []
    for arg in args:
        if z3.is_bool(arg):
            kinds.append("bool")
        elif z3.is_bv(arg) and arg.size() == 64:
            kinds.append("i64")
        else:
            raise ValueError("unsupported exercise argument")
    require(
        len({arg.sexpr() for arg in args}) == len(args), "duplicate exercise argument"
    )

    domain = []
    for value, safe in terms.pre:
        require(z3.is_bool(value) and z3.is_bool(safe), "invalid precondition")
        domain.extend((safe, value))
    require(type(terms.body) is tuple and len(terms.body) == 2, "invalid body")
    require(z3.is_bool(terms.body[1]), "invalid body safety")
    for value, safe in terms.post:
        require(z3.is_bool(value) and z3.is_bool(safe), "invalid postcondition")

    def constant(kind, value):
        if kind == "bool":
            require(value in _BOOL, "invalid boolean witness")
            return z3.BoolVal(value == "true")
        try:
            number = int(value)
        except (ValueError, TypeError) as error:
            raise ValueError("invalid integer witness") from error
        require(
            str(number) == value and -(1 << 63) <= number < (1 << 63),
            "invalid integer witness",
        )
        return z3.BitVecVal(number, 64)

    def evaluate(expression, substitutions):
        return z3.simplify(
            z3.substitute(expression, *substitutions) if substitutions else expression
        )

    def boolean(expression, substitutions):
        value = evaluate(expression, substitutions)
        require(z3.is_true(value) or z3.is_false(value), "nonconcrete exercise term")
        return z3.is_true(value)

    def case(values, origin):
        require(
            type(values) in (tuple, list) and len(values) == len(args),
            "invalid witness",
        )
        values = tuple(values)
        substitutions = [
            (arg, constant(kind, value))
            for arg, kind, value in zip(args, kinds, values)
        ]
        if not all(boolean(condition, substitutions) for condition in domain):
            return None
        require(boolean(terms.body[1], substitutions), "proved body is unsafe")
        require(
            all(
                boolean(safe, substitutions) and boolean(value, substitutions)
                for value, safe in terms.post
            ),
            "proved postcondition is false or unsafe",
        )
        result = evaluate(terms.body[0], substitutions)
        if z3.is_true(result):
            expected = "true"
        elif z3.is_false(result):
            expected = "false"
        elif z3.is_bv_value(result) and result.size() == 64:
            number = result.as_long()
            expected = str(number if number < 1 << 63 else number - (1 << 64))
        else:
            raise ValueError("unsupported exercise result")
        return {"args": list(values), "expected": expected, "origin": origin}

    # Sweep each coordinate before moving to the next magnitude. Even a
    # small quota can then reach multiple parameters. Cap candidate work
    # independently of the size of the Cartesian product.
    axes = [_BOOL if kind == "bool" else _I64 for kind in kinds]
    zero = tuple(axis[0] for axis in axes)
    boundary = [zero]
    for i in range(1, len(_I64)):
        for position, axis in enumerate(axes):
            if i < len(axis):
                candidate = list(zero)
                candidate[position] = axis[i]
                boundary.append(tuple(candidate))
    boundary.extend(
        tuple(axis[i % len(axis)] for axis in axes) for i in range(1, len(_I64))
    )
    boundary.extend(itertools.islice(itertools.product(*axes), 32))
    seen = set()
    cases = []
    candidates = ((values, "boundary") for values in boundary)
    if draws is not None:
        import exercise_sampling

        candidates = exercise_sampling.interleave(
            candidates, exercise_sampling.arguments(kinds, draws, domain_witness)
        )
    for values, origin in candidates:
        if values in seen:
            continue
        seen.add(values)
        item = case(values, origin)
        if item is not None:
            cases.append(item)
            if len(cases) == limit:
                return cases

    # Reuse the solver's actual satisfying assignment from the domain
    # obligation. Check the same predicates again before executing it.
    if tuple(domain_witness) not in seen or not cases:
        item = case(domain_witness, "solver")
        require(item is not None, "invalid proof domain witness")
        cases.append(item)
    return cases
