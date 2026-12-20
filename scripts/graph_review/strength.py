"""Finite exact strength analysis for the checked scalar order fragment.

For k integer inputs, retain constants and the first/last 3k+2 values in
all gaps. In a gap, each input partition cell is determined by ordering,
equalities and whether each intervening subgap contains zero, one or at
least two integers. Packing distinct inputs from an anchor with distance
min(original distance, 3) preserves those properties. If every distance
is at most three, the entire gap fits. Otherwise leave one distance of
at least three uncompressed, packing from the left anchor up to that
distance and from the right anchor down to it. Each packed side uses at
most 3k positions, and the remaining space still fits two spare values.
For each input retain anchors and the first two integers in each result
gap. All predicates are constant inside each such gap.
"""

from itertools import product

import contract_order as order

MAX_WORK = 8_000_000


class Model(order.Contract):
    """The ordinary comparison model, retaining each compiled clause."""

    def __init__(self, node):
        self._clause_groups = []
        try:
            super().__init__(node)
        except (KeyError, TypeError, IndexError, RecursionError, OverflowError) as exc:
            raise ValueError("unsupported contract") from exc
        self.pre_clauses, self.post_clauses = self._clause_groups
        self.literals = self.constants.copy()
        self.constants.update((order.LO, order.HI))

    def clauses(self, trees):
        # The base parser seeds the interval endpoints before parsing
        # requires. Track which anchors actually occur in predicates,
        # then restore the domain endpoints before any enumeration.
        if not self._clause_groups:
            self.constants = set()
        order.require(type(trees) is list and len(trees) <= 32, "contract count")
        predicates = [self.parse(tree, "bool") for tree in trees]
        self._clause_groups.append(predicates)
        return lambda env: all(test(env) for test in predicates)


def _representatives(constants, k):
    if not k:
        return ()
    result = set(constants)
    width = 3 * k + 2
    for a, b in zip(constants, constants[1:]):
        for step in range(1, min(width + 1, b - a)):
            result.add(a + step)
            result.add(b - step)
    return sorted(result)


def _results(constants, args):
    anchors = sorted({*constants, *(x for x in args if type(x) is int)})
    for a, b in zip(anchors, anchors[1:]):
        yield a
        if b - a >= 2:
            yield a + 1
        if b - a >= 3:
            yield a + 2
    yield anchors[-1]


def analyze(model):
    """Return deterministic witnesses and per-clause relative necessity."""
    order.require(isinstance(model, Model), "expected strength.Model")
    constants = sorted(model.constants)
    k = model.types.count("i64")
    integers = _representatives(constants, k)
    domains = [integers if t == "i64" else (False, True) for t in model.types]
    input_count = len(integers) ** k * 2 ** (len(domains) - k)
    result_cap = 2 if model.result == "bool" else 3 * (len(constants) + k) - 2
    clauses = len(model.pre_clauses) + len(model.post_clauses)
    work = input_count * (result_cap + 1) * (model.size + 2 * clauses + 1)
    order.require(work <= MAX_WORK, "strength exceeds valuation budget")
    pre_base = [False] * len(model.pre_clauses)
    post_base = [False] * len(model.post_clauses)
    pre_witness = [None] * len(model.pre_clauses)
    post_witness = [None] * len(model.post_clauses)
    witnesses = {}
    domain = False
    ambiguous = False
    infeasible = False
    for args in product(*domains):
        pre = [p(args) for p in model.pre_clauses]
        failures = sum(not x for x in pre)
        for i, value in enumerate(pre):
            if failures == int(not value):
                pre_base[i] = True
                if not value and pre_witness[i] is None:
                    pre_witness[i] = {"args": list(args)}
        if failures:
            continue
        domain = True
        witnesses.setdefault("domain", {"args": list(args)})
        permitted = []
        candidates = (
            (False, True) if model.result == "bool" else _results(constants, args)
        )
        for result in candidates:
            env = (*args, result)
            post = [p(env) for p in model.post_clauses]
            failures = sum(not x for x in post)
            for i, value in enumerate(post):
                if failures == int(not value):
                    post_base[i] = True
                    if not value and post_witness[i] is None:
                        post_witness[i] = {"args": list(args), "result": result}
            if not failures:
                if len(permitted) < 2:
                    permitted.append(result)
        if not permitted:
            infeasible = True
            witnesses.setdefault("empty_result", {"args": list(args)})
        else:
            witnesses.setdefault(
                "feasible", {"args": list(args), "result": permitted[0]}
            )
            if len(permitted) == 2:
                ambiguous = True
                witnesses.setdefault(
                    "ambiguous", {"args": list(args), "results": permitted}
                )

    def rows(bases, values):
        result = []
        for i, (base, witness) in enumerate(zip(bases, values)):
            status = (
                "essential"
                if witness is not None
                else "redundant"
                if base
                else "vacuous"
            )
            row = {"index": i, "status": status}
            if witness is not None:
                row["witness"] = witness
            result.append(row)
        return result

    return {
        "status": "empty_domain"
        if not domain
        else "infeasible"
        if infeasible
        else "feasible",
        "ambiguous": ambiguous,
        "witnesses": witnesses,
        "clauses": {
            "requires": rows(pre_base, pre_witness),
            "ensures": rows(post_base, post_witness),
        },
        "work_upper": work,
    }
