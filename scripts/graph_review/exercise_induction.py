"""Select bounded concrete exercise cases for proved scalar induction rows.

The caller owns proof admission and interpreter replay. This module never uses a
recursive summary as an expected return: each selected result comes from an
independent bounded evaluation of the actual checked function graph.
"""

import itertools

import z3

import body_proof
import call_eval
import prove_calls
import induction_replay
import induction_terms
from exercise_sampling import scalar, interleave
from regression import require

_I64 = ("0", "1", "-1", str(-(1 << 63)), str((1 << 63) - 1))
_BOOL = ("false", "true")


class _Depth(Exception):
    pass


class _Fuel(Exception):
    pass


class _Bounded:
    def tick(self):
        self.steps += 1
        if self.steps > induction_replay.MAX_STEPS:
            raise _Fuel()

    def call(self, key, args):
        if len(self.stack) >= induction_replay.MAX_DEPTH:
            raise _Depth()
        return super().call(key, args)


class _Evaluator(_Bounded, induction_replay.Evaluator):
    pass


class _WordEvaluator(_Bounded, induction_replay.BitwiseEvaluator):
    pass


def select(nodes, node, quota, probes=None, *, draws=None):
    """Return (concrete cases, reason); a reason is present only with no case.

    Cases are unique canonical scalar argument tuples and exact returned values.
    No result or reason implies proof, coverage, or interpreter agreement.
    """
    require(type(quota) is int and 1 <= quota <= 16, "invalid induction exercise quota")
    require(type(nodes) is dict and type(node) is dict, "invalid induction inventory")
    key = node.get("id")
    require(
        type(key) is str and key in nodes and nodes[key] == node,
        "invalid induction root",
    )
    require(
        all(
            type(k) is str and type(v) is dict and v.get("kind") == "function"
            for k, v in nodes.items()
        ),
        "invalid function inventory",
    )
    try:
        words = prove_calls.uses_bitwise(nodes)
        terms, edges = induction_terms.lower(nodes, key, allow_bitwise=words)
        params = node["params"]
        require(
            type(params) is list and len(params) == len(terms.args) <= 4,
            "invalid parameters",
        )
        kinds = [p["type_id"] for p in params]
        require(all(k in ("i64", "bool") for k in kinds), "unsupported parameters")
        require(node["return_type_id"] in ("i64", "bool"), "unsupported return")
        domain = [condition for value, safe in terms.pre for condition in (safe, value)]
        state, domain_witness = body_proof._check(domain, terms.args)
        if state == "unsat":
            return [], "empty_domain"
        if state != "sat":
            return [], "solver_unknown"

        cases, seen = [], set()
        failure = set()

        def attempt(values, origin):
            values = tuple(values)
            if values in seen:
                return
            seen.add(values)
            if len(values) != len(kinds):
                raise ValueError("invalid witness")
            concrete, substitutions = [], []
            for variable, kind, value in zip(terms.args, kinds, values, strict=True):
                if kind == "bool":
                    require(value in _BOOL, "invalid boolean witness")
                    concrete.append(value == "true")
                    substitutions.append((variable, z3.BoolVal(value == "true")))
                else:
                    require(type(value) is str, "invalid integer witness")
                    number = int(value)
                    require(
                        str(number) == value and -(1 << 63) <= number < 1 << 63,
                        "invalid integer witness",
                    )
                    concrete.append(number)
                    substitutions.append((variable, z3.BitVecVal(number, 64)))
            for predicate in domain:
                check = z3.simplify(
                    z3.substitute(predicate, *substitutions)
                    if substitutions
                    else predicate
                )
                require(z3.is_true(check) or z3.is_false(check), "nonconcrete domain")
                if z3.is_false(check):
                    return
            worker = _WordEvaluator(nodes) if words else _Evaluator(nodes)
            try:
                result = worker.call(key, concrete)
            except (_Depth, RecursionError):
                failure.add("depth_limit")
                return
            except (_Fuel, induction_replay.Limit):
                failure.add("fuel_limit")
                return
            except call_eval.Fault:
                raise ValueError("unexpected failure in admitted model")
            if node["return_type_id"] == "bool":
                require(type(result) is bool, "invalid concrete boolean result")
                expected = "true" if result else "false"
            else:
                require(
                    type(result) is int and -(1 << 63) <= result < 1 << 63,
                    "invalid concrete integer result",
                )
                expected = str(result)
            cases.append(dict(args=list(values), expected=expected, origin=origin))

        if probes is not None:
            for values in probes:
                attempt(values, "reduction")
                if len(cases) == quota:
                    break
            return cases, None

        axes = [_BOOL if kind == "bool" else _I64 for kind in kinds]
        zero = tuple(axis[0] for axis in axes)
        boundary = [zero]
        for i in range(1, len(_I64)):
            for position, axis in enumerate(axes):
                if i < len(axis):
                    candidate = list(zero)
                    candidate[position] = axis[i]
                    boundary.append(tuple(candidate))
        boundary.extend(itertools.islice(itertools.product(*axes), 32))
        proposals = [(values, "boundary") for values in boundary]
        if draws is not None:
            seeded = [
                (
                    [
                        scalar(kind, words[i % 8], iteration)
                        for i, kind in enumerate(kinds)
                    ],
                    "seeded",
                )
                for iteration, words in enumerate(draws)
            ]
            proposals = interleave(proposals, seeded)
        for values, origin in proposals:
            attempt(values, origin)
            if len(cases) == quota:
                return cases, None

        # First search for small ranks in the base and recursive regions. A
        # later unrestricted witness still covers domains excluding small ranks.
        guards = [z3.Not(z3.Or(*(e["guard"] for e in edges)))] if edges else []
        guards.extend(e["guard"] for e in edges[:8])
        if not edges and not cases:
            guards.append(z3.BoolVal(True))
        for guard in guards:
            bounds = []
            if kinds and kinds[0] == "i64":
                bounds = [
                    terms.args[0] >= 0,
                    terms.args[0] < induction_replay.MAX_DEPTH,
                ]
            for conditions in [[guard, *bounds], [guard]] if bounds else [[guard]]:
                state, values = body_proof._check(domain + conditions, terms.args)
                if state == "unknown":
                    failure.add("solver_unknown")
                elif state == "sat":
                    attempt(values, "solver")
                    if len(cases) == quota:
                        return cases, None
        attempt(domain_witness, "solver")
        if cases:
            return cases, None
        for reason in (
            "depth_limit",
            "fuel_limit",
            "solver_unknown",
        ):
            if reason in failure:
                return [], reason
        return [], "unsupported"
    except (
        ValueError,
        KeyError,
        TypeError,
        IndexError,
        AttributeError,
        RecursionError,
        z3.Z3Exception,
    ):
        return [], "unsupported"
