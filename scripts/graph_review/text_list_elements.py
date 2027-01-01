"""Element-local text policies over every representable vector length.

Each clause is either a predicate on the length alone or a direct universal
whose predicate reads only the current element. An admitted list therefore
consists of an admitted length and independently admitted words. For a
universal p after the element clauses q:

* Empty case. The authenticated loop starts at zero and stops at the length,
  so it never evaluates p on an empty list.
* Step. At index k < length the earlier clauses give q(names[k]). Showing that
  q(word) implies p(word) without a fault, for one arbitrary word, lets the
  loop advance to k + 1. Neither k nor any other element occurs in p.

Conversely, a word with q and not p refutes the policy at any admitted nonempty
length by repetition. No list length is enumerated in either direction.
"""

import z3

from list_contracts import COMPARE, place, solve
from list_replay import MAX_TEXTS, TEXT_VECTOR
from regression import require
import text_list_contracts as base

# vec_ops::TEXT_LIMIT, the most strings one vector holds on every engine.
MAX_LENGTH = 1_048_576
MAX_EVENTS = 64


def need(ok):
    require(ok, "unsupported element-local text policy")


def names(expr, identity):
    return expr["kind"] == "place" and place(expr) == identity


def measures(expr, items):
    return (
        expr["kind"] == "call"
        and expr["callee"] == "core.vec.len"
        and len(expr["args"]) == 1
        and names(expr["args"][0], items)
    )


def admit(predicate, items, index):
    """Reject every read except the current element and the element at length.

    The loop guard puts the current index in bounds. A read at the length is
    out of bounds in every list, so its fault depends on no element.
    """

    def text(expr):
        if expr["kind"] == "borrowed_utf8_literal":
            return
        need(
            expr["kind"] == "call"
            and expr["callee"] == "core.vec.str-at"
            and len(expr["args"]) == 2
        )
        vector, at = expr["args"]
        need(
            vector["type_id"] == TEXT_VECTOR
            and names(vector, items)
            and (names(at, index) or measures(at, items))
        )

    pending = [predicate]
    while pending:
        expr = pending.pop()
        kind = expr["kind"]
        need(expr["type_id"] == "bool")
        if kind == "bool":
            continue
        if kind == "unary":
            need(expr["op"] == "!")
            pending.append(expr["value"])
        elif kind == "call":
            need(
                expr["callee"] in ("core.str.starts_with", base.CONTAINS)
                and len(expr["args"]) == 2
                and expr["args"][1]["kind"] == "borrowed_utf8_literal"
            )
            text(expr["args"][0])
        else:
            need(kind == "binary" and expr["op"] in ("&&", "||", "==", "!="))
            sides = expr["left"], expr["right"]
            if expr["op"] in ("==", "!=") and sides[0]["type_id"] == "str":
                for side in sides:
                    text(side)
            else:
                pending.extend(sides)


def scalar(expr, items, length, result=None):
    """Evaluate a fault-free predicate on the length and the boolean result."""
    kind = expr["kind"]
    if kind == "bool":
        return z3.BoolVal(expr["value"])
    if kind == "place":
        need(result is not None and names(expr, result[0]))
        return result[1]

    def read(value):
        return scalar(value, items, length, result)

    def size(value):
        if value["kind"] == "usize":
            number = int(value["value"])
            need(0 <= number <= 2**32 - 1)
            return z3.IntVal(number)
        need(measures(value, items))
        return length

    if kind == "unary":
        need(expr["op"] == "!" and expr["type_id"] == "bool")
        return z3.Not(read(expr["value"]))
    need(kind == "binary")
    op, left, right = expr["op"], expr["left"], expr["right"]
    need(left["type_id"] == right["type_id"])
    if left["type_id"] == "usize":
        need(op in COMPARE)
        return COMPARE[op](size(left), size(right))
    need(left["type_id"] == "bool" and op in ("&&", "||", "==", "!="))
    a, b = read(left), read(right)
    if op in ("&&", "||"):
        return z3.And(a, b) if op == "&&" else z3.Or(a, b)
    return COMPARE[op](a, b)


def steps(nodes, target, length, used):
    """Admit all clauses before proving any, including those after a failure."""
    items = target["params"][0]["id"]
    body = scalar(target["body"]["tail"], items, length)
    result = []
    for phase in ("requires", "ensures"):
        known = (target["result_id"], body) if phase == "ensures" else None
        for expr in target[phase + "_graph"]:
            outer = dict(function=target["id"], phase=phase, clause=expr["id"])
            if not expr.get("callee", "").startswith("quantifier:"):
                result.append((outer, None, scalar(expr, items, length, known), None))
                continue
            mode, at, start = base.quantifier(nodes, target, phase, expr)
            need(mode == "checked" and start == 0)
            used.update((expr["callee"], at["id"]))
            index, vector = (p["id"] for p in at["params"])
            predicate = at[phase + "_graph"][0]
            admit(predicate, vector, index)
            inner = dict(function=at["id"], phase=phase, clause=predicate["id"])
            result.append((outer, inner, predicate, (index, vector)))
    return result


def satisfy(*conditions):
    state, model = solve(conditions)
    require(state != z3.unknown, "solver_unknown")
    return model


def shortest(length, *conditions):
    """Find the least replayable length. Exhaustion never means a proof."""
    model = satisfy(*conditions, length <= MAX_TEXTS)
    require(model is not None, "unsupported text list replay budget")
    while model is not None:
        best = model.eval(length, model_completion=True).as_long()
        model = satisfy(*conditions, length < best)
    return best


def prove(nodes, target, words, used):
    length = z3.Int("length")
    admitted = steps(nodes, target, length, used)
    # One symbolic word. Its index is zero in a list of one, so a read at the
    # length faults here exactly as it does at any index of any longer list.
    case = base.Case(words, 1)
    word = case.values[0]
    element = case.path
    sizes = [length >= 0, length <= MAX_LENGTH]
    rows, passed_steps, domain = [], [], None

    def chosen(model):
        return words[model.eval(word, model_completion=True).as_long()]

    def refuted(values, site, domain_id, category, outer=None, position=None):
        failure = dict(site, status=base.fault_status(domain_id, category))
        trace = []
        for before, inner in passed_steps:
            if inner is not None:
                trace.extend([dict(inner, outcome="passed")] * len(values))
            trace.append(dict(before, outcome="passed"))
        last = dict(site, outcome="failed" if domain_id == "contract" else "aborted")
        if outer is None:
            trace.append(last)
        else:
            failure["index"] = position
            trace.extend([dict(site, outcome="passed")] * position)
            trace.extend([last, dict(outer, outcome="aborted")])
        require(len(trace) <= MAX_EVENTS, "unsupported text list replay budget")
        rows[-1].update(status="refuted")
        return rows, (values, failure, trace)

    for outer, inner, expr, binders in admitted:
        phase = outer["phase"]
        if phase == "ensures" and domain is None:
            domain = list(sizes), element
        row = dict(clause=outer["clause"], phase=phase, status="proved")
        rows.append(row)
        if inner is None:
            row["rule"] = "length"
            if phase == "ensures":
                # A nonempty list exists only if some word passed so far.
                bad = [*sizes, z3.Not(expr), z3.Or(length == 0, element)]
                if satisfy(*bad) is not None:
                    size = shortest(length, *bad)
                    values = [chosen(satisfy(element))] * size if size else []
                    return refuted(values, outer, "contract", "contract")
            sizes.append(expr)
            passed_steps.append((outer, None))
            continue
        row.update(rule="element_induction", empty="no_iteration", step="proved")
        index, vector = binders
        faults, failures = [], []
        passed = case.term(expr, {index: 0, vector: case.values}, element, faults)
        for condition, domain_id, category in faults:
            failures.append((z3.And(element, condition), domain_id, category))
            element = z3.And(element, z3.Not(condition))
        if phase == "ensures":
            failures.append(
                (z3.And(element, z3.Not(passed)), "contract", "contract")
            )
        element = z3.And(element, passed)
        nonempty = [*sizes, length >= 1]
        model = None
        if failures:
            model = satisfy(*nonempty, z3.Or(*[f[0] for f in failures]))
        if model is not None:
            _, domain_id, category = next(
                f
                for f in failures
                if z3.is_true(model.eval(f[0], model_completion=True))
            )
            size = shortest(length, *nonempty)
            # Put the failure last when some word passes this clause too.
            # Otherwise every admitted word fails, and the first one is reached.
            good, bad = satisfy(element), chosen(model)
            values = [bad] * size if good is None else [chosen(good)] * size
            position = 0 if good is None else size - 1
            values[position] = bad
            row["step"] = "refuted"
            return refuted(values, inner, domain_id, category, outer, position)
        passed_steps.append((outer, inner))

    bounds, element = domain
    require(
        satisfy(*bounds, z3.Or(length == 0, element)) is not None, "empty_domain"
    )
    # Requirements that no element can meet leave only the empty list. Then even
    # a length guarantee, such as an exact zero, follows from their vacuity.
    require(
        satisfy(*bounds, length >= 1, element) is not None, "empty_element_domain"
    )
    return rows, None


def scope():
    return dict(
        max_length=MAX_LENGTH,
        lengths="all_representable",
        method="element_local_induction",
        proof=dict(
            empty="loop_exits_before_any_predicate",
            step="clauses_at_k_imply_predicate_at_k",
            reads="current_element_or_fault_at_length",
            cross_element="unsupported",
        ),
        replay=dict(max_elements=MAX_TEXTS, max_events=MAX_EVENTS),
    )
