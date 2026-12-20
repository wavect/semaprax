"""What a frozen requirement rules out: a bounded deterministic mutant bank.

The requirement (approved finite domain, protected ensures slots, independent
scenarios) is frozen separately from implementation code. Mutants are
type-preserving rewrites of the checked body held only in memory; they are
never written as source, compiled, published or executed outside the checked
evaluator. A surviving mutant is a review question, not a verdict on intent.
"""

import itertools

import checked_eval as ce
import smt_encode as se
from contract_delta import render_value
from graph_ir import BOOL, RANGES, Expr, Record, Unsupported, render, shape

REQUIREMENT_SCHEMA = "semaprax.contract-review.requirement.v1"
SCENARIO_KINDS = ("expected_result", "undesirable_result", "excluded_input")
BOUNDARY = {"<": "<=", "<=": "<", ">": ">=", ">=": ">"}
MAX_MUTANTS = 64
ENUM_CAP = 200_000
REVIEW_ISSUE = "#1011"


class RequirementError(ValueError):
    pass


def leaf_paths(fn):
    """[(display path, smt symbol, type)] for every scalar parameter leaf."""
    out = []

    def walk(path, symbol, ty):
        if isinstance(ty, Record):
            for i, (_, name, fty) in enumerate(ty.fields):
                walk(f"{path}.{name}", f"{symbol}_{i}", fty)
        else:
            out.append((path, symbol, ty))
    for i, (name, ty) in enumerate(fn.params):
        walk(name, f"p{i}", ty)
    return out


def convert(value, ty, where):
    """Scenario JSON (field names, JSON ints/bools) -> evaluator value."""
    if isinstance(ty, Record):
        if not isinstance(value, dict) or set(value) != {name for _, name, _ in ty.fields}:
            raise RequirementError(f"{where}: fields must be exactly {[n for _, n, _ in ty.fields]}")
        return {fid: convert(value[name], fty, f"{where}.{name}") for fid, name, fty in ty.fields}
    if ty == BOOL:
        if type(value) is not bool:
            raise RequirementError(f"{where}: expected bool")
        return value
    lo, hi = RANGES[ty]
    if type(value) is not int or not lo <= value <= hi:
        raise RequirementError(f"{where}: expected {ty}")
    return value


def validate(fn, req):
    if not isinstance(req, dict) or req.get("schema") != REQUIREMENT_SCHEMA:
        raise RequirementError("requirement schema")
    allowed = {"schema", "requirement_id", "function", "protected_clauses", "approved_domain", "scenarios"}
    if set(req) - allowed:
        raise RequirementError(f"unknown requirement keys {sorted(set(req) - allowed)}")
    if req.get("function") != fn.id:
        raise RequirementError("requirement names a different function")
    slots = {s for s, _ in fn.requires} | {s for s, _ in fn.ensures}
    protected = req.get("protected_clauses")
    if not isinstance(protected, list) or len(set(protected)) != len(protected) or not set(protected) <= slots:
        raise RequirementError("protected_clauses must be distinct existing clause slots")
    domain = req.get("approved_domain")
    paths = leaf_paths(fn)
    if not isinstance(domain, dict) or set(domain) != {p for p, _, _ in paths}:
        raise RequirementError(f"approved_domain must bound exactly {[p for p, _, _ in paths]}")
    bounds = []
    for path, symbol, ty in paths:
        lo, hi = (domain[path] + [None, None])[:2] if isinstance(domain[path], list) and len(domain[path]) == 2 else (None, None)
        if ty == BOOL:
            if [lo, hi] not in ([False, False], [False, True], [True, True]):
                raise RequirementError(f"{path}: bool bounds")
            bounds.append((path, symbol, ty, int(lo), int(hi)))
            continue
        tlo, thi = RANGES[ty]
        if type(lo) is not int or type(hi) is not int or not tlo <= lo <= thi or not tlo <= hi <= thi:
            raise RequirementError(f"{path}: integer bounds within {ty}")
        bounds.append((path, symbol, ty, lo, hi))
    scenarios = []
    for item in req.get("scenarios") or []:
        if not isinstance(item, dict) or item.get("kind") not in SCENARIO_KINDS or not isinstance(item.get("id"), str):
            raise RequirementError("scenario shape")
        inputs = item.get("input")
        if not isinstance(inputs, dict) or set(inputs) != {n for n, _ in fn.params}:
            raise RequirementError(f"scenario {item['id']}: input must name every parameter")
        env = {f"p{i}": convert(inputs[n], ty, f"{item['id']}.{n}") for i, (n, ty) in enumerate(fn.params)}
        result = None
        if item["kind"] != "excluded_input":
            result = convert(item.get("result"), fn.ret, f"{item['id']}.result")
        scenarios.append((item["id"], item["kind"], env, result))
    return protected, bounds, scenarios


def _walk(e):
    yield e
    for kid in e.kids:
        yield from _walk(kid)


def _replace(root, target, new):
    if root is target:
        return new
    if not root.kids:
        return root
    kids = tuple(_replace(k, target, new) for k in root.kids)
    return root if all(a is b for a, b in zip(kids, root.kids)) else root.with_kids(kids)


def _zero(ty, eid):
    if isinstance(ty, Record):
        return Expr("rec", eid, ty, kids=[_zero(t, eid) for _, _, t in ty.fields], field=tuple(f for f, _, _ in ty.fields))
    return Expr("lit", eid, ty, value=(True if ty == BOOL else 0))


def _well_typed(e):
    k, kids = e.kind, e.kids
    if k == "bin" and e.op in ("+", "-", "*"):
        return kids[0].ty == kids[1].ty == e.ty and all(map(_well_typed, kids))
    if k == "bin":
        return kids[0].ty == kids[1].ty and e.ty == BOOL and all(map(_well_typed, kids))
    if k == "if":
        return kids[0].ty == BOOL and kids[1].ty == kids[2].ty == e.ty and all(map(_well_typed, kids))
    if k == "rec":
        return all(kid.ty == e.ty.field(f)[2] for f, kid in zip(e.field, kids)) and all(map(_well_typed, kids))
    return all(map(_well_typed, kids))


def mutants(fn):
    """Deterministic, bounded, type-checked bank: (id, operator, site, expr|None, invalid reason)."""
    body, bank = fn.body, []
    same = [i for i, (_, t) in enumerate(fn.params) if t == fn.ret]
    if same:
        bank.append(("noop", body.id, Expr("var", body.id, fn.ret, name=f"p{same[0]}", label=fn.params[same[0]][0])))
    else:
        bank.append(("noop", body.id, None))
    bank.append(("constant_success", body.id, _zero(fn.ret, body.id)))
    for node in _walk(body):
        if node.kind == "bin" and node.op in ("+", "-"):
            l, r = node.kids
            bank.append(("drop_operand", node.id, l))
            bank.append(("swap_operands" if node.op == "-" else "commute", node.id, node.with_kids((r, l))))
        elif node.kind == "bin" and node.op in BOUNDARY:
            bank.append(("wrong_boundary", node.id, Expr("bin", node.id, node.ty, BOUNDARY[node.op], node.kids)))
        elif node.kind == "if":
            bank.append(("omit_else", node.id, node.kids[1]))
            bank.append(("omit_then", node.id, node.kids[2]))
        elif node.kind == "var" and node.name.startswith("p"):
            for j, (name, ty) in enumerate(fn.params):
                if ty == node.ty and f"p{j}" != node.name:
                    bank.append(("identity_swap", node.id, Expr("var", node.id, ty, name=f"p{j}", label=name)))
    out, original = [], shape(body)
    for index, item in enumerate(bank[:MAX_MUTANTS]):
        operator, site, replacement = item
        mid = f"m{index:02d}.{operator}"
        if replacement is None:
            out.append((mid, operator, site, None, "no parameter has the result type"))
            continue
        target = body if operator in ("noop", "constant_success") else _find(body, site, operator, replacement)
        candidate = replacement if target is body and operator in ("noop", "constant_success") else _replace(body, target, replacement)
        if candidate.ty != fn.ret or not _well_typed(candidate):
            out.append((mid, operator, site, None, "type_error"))
        elif shape(candidate) == original:
            out.append((mid, operator, site, None, "identical_to_original"))
        else:
            out.append((mid, operator, site, candidate, None))
    return out, max(0, len(bank) - MAX_MUTANTS)


def _find(body, site, operator, replacement):
    for node in _walk(body):
        if node.id != site:
            continue
        if operator in ("omit_else", "omit_then") and node.kind == "if":
            return node
        if operator == "drop_operand" and node.kind == "bin" and node.kids[0] is replacement:
            return node
        if operator in ("commute", "swap_operands", "wrong_boundary") and node.kind == "bin" and node.kids and \
                {node.kids[0], node.kids[1]} == {replacement.kids[0], replacement.kids[1]}:
            return node
        if operator == "identity_swap" and node.kind == "var":
            return node
    raise AssertionError(f"mutation site {site} not found")


def _env(bounds, combo, fn):
    model = {symbol: (bool(v) if ty == BOOL else v) for (_, symbol, ty, _, _), v in zip(bounds, combo)}
    return {f"p{i}": se.rebuild(f"p{i}", ty, model) for i, (_, ty) in enumerate(fn.params)}


def _values(env, fn, reveal):
    if not reveal:
        return "redacted"
    return {n: render_value(env[f"p{i}"]) for i, (n, _) in enumerate(fn.params)}


def assess(fn, req, solver=None, reveal=False):
    protected, bounds, scenarios = validate(fn, req)
    post = [(s, e) for s, e in fn.ensures if s in protected]
    report = {"requirement_id": req.get("requirement_id"), "function": fn.id, "protected_clauses": protected,
              "unprotected_clauses": [s for s, _ in fn.ensures if s not in protected], "review": REVIEW_ISSUE}
    if fn.body is None:
        report.update(status="unsupported", reason=fn.body_unsupported)
        return report
    size = 1
    for _, _, _, lo, hi in bounds:
        size *= max(0, hi - lo + 1)
    accepted, domain = [], {"inputs": size}
    if size <= ENUM_CAP:
        for combo in itertools.product(*(range(lo, hi + 1) for _, _, _, lo, hi in bounds)):
            env = _env(bounds, combo, fn)
            if ce.run_clauses(fn.requires, env)["outcome"] == "accepted":
                accepted.append(env)
        domain.update(method="enumerated", accepted=len(accepted), status="nonempty" if accepted else "empty")
    else:
        try:
            domain.update(method="smt", **_smt_domain(fn, bounds, solver))
        except Unsupported as exc:
            domain.update(method="smt", status="unestablished", solver_status="unsupported_" + exc.reason)
    report["domain"] = domain
    bank, truncated = mutants(fn)
    report["mutants_truncated"] = truncated
    report["specification"] = _challenge(fn, post, accepted, scenarios, domain, reveal)
    rows = []
    for mid, operator, site, candidate, invalid in bank:
        row = {"id": mid, "operator": operator, "site": site}
        if invalid:
            row.update(status="invalid", reason=invalid)
        elif domain["status"] == "empty":
            row.update(status="inconclusive", reason="empty_domain")
        elif domain["method"] == "enumerated":
            row.update(_score_enumerated(fn, post, candidate, accepted, reveal))
            row["text"] = render(candidate, fn.names())
        elif solver is None:
            row.update(status="inconclusive", reason="domain_not_enumerated_and_solver_not_provisioned")
        else:
            try:
                row.update(_score_smt(fn, post, candidate, bounds, solver, domain, reveal))
            except Unsupported as exc:
                row.update(status="unsupported", reason=exc.reason)
            row["text"] = render(candidate, fn.names())
        if candidate is not None:
            row["independent_tests_rejecting"] = _tests(fn, candidate, scenarios)
        rows.append(row)
    report["mutants"] = rows
    report["missing_distinctions"] = _missing(rows, report["specification"])
    report["status"] = "assessed" if domain["status"] == "nonempty" else "inconclusive"
    return report


def _differs(a, b):
    return a["outcome"] != b["outcome"] or (a["outcome"] == "value" and a["value"] != b["value"])


def _score_enumerated(fn, post, candidate, accepted, reveal):
    killed, difference = {}, None
    for env in accepted:
        original = ce.run_body(fn.body, env)
        mutated = ce.run_body(candidate, env)
        if mutated["outcome"] == "fault":
            killed.setdefault("checked_operation_failure", _values(env, fn, reveal))
        else:
            verdict = ce.run_clauses(post, dict(env, r=mutated["value"]))
            if verdict["outcome"] != "accepted":
                killed.setdefault(verdict["clause"], _values(env, fn, reveal))
        if difference is None and _differs(original, mutated):
            difference = _values(env, fn, reveal)
    if killed:
        return {"status": "killed", "rejected_by": sorted(killed), "distinguishing_example": killed[sorted(killed)[0]]}
    if difference is not None:
        return {"status": "surviving_with_difference", "distinguishing_example": difference}
    return {"status": "equivalent_within_enumerated_domain"}


def _bound_ranges(bounds):
    return [(symbol, lo, hi) for _, symbol, ty, lo, hi in bounds if ty != BOOL]


def _bool_pins(bounds):
    return [symbol if lo else f"(not {symbol})" for _, symbol, ty, lo, hi in bounds if ty == BOOL and lo == hi]


def _smt_setup(fn, bounds):
    decls, env = [], {}
    for i, (_, ty) in enumerate(fn.params):
        env[f"p{i}"] = se.leaves(f"p{i}", ty, decls)
    enc = se.Encoder()
    return decls, env, enc, se.accepted(enc.clauses(fn.requires, env))


def _smt_domain(fn, bounds, solver):
    if solver is None:
        return {"status": "unestablished", "solver_status": "not_provisioned"}
    decls, _, _, pre = _smt_setup(fn, bounds)
    answer = solver.solve(se.script(decls, [pre] + _bool_pins(bounds), _bound_ranges(bounds)), decls)
    if answer["status"] == "unsat":
        return {"status": "empty", "solver_status": "unsat"}
    if answer["status"] == "sat":
        env = {f"p{i}": se.rebuild(f"p{i}", ty, answer["model"]) for i, (_, ty) in enumerate(fn.params)}
        if ce.run_clauses(fn.requires, env)["outcome"] == "accepted":
            return {"status": "nonempty", "solver_status": "sat"}
        return {"status": "unestablished", "solver_status": "replay_mismatch"}
    return {"status": "unestablished", "solver_status": answer["status"]}


def _score_smt(fn, post, candidate, bounds, solver, domain, reveal):
    if domain["status"] != "nonempty":
        return {"status": "inconclusive", "reason": f"domain_{domain['solver_status']}"}
    decls, env, enc, pre = _smt_setup(fn, bounds)
    orig_v, orig_ok = enc.enc(fn.body, env)
    mut_v, mut_ok = enc.enc(candidate, env)
    post_terms = enc.clauses(post, dict(env, r=mut_v))
    extra = _bool_pins(bounds)
    kill = solver.solve(se.script(decls, [pre, se.disj(se.neg(mut_ok), se.neg(se.accepted(post_terms)))] + extra,
                                  _bound_ranges(bounds)), decls)
    if kill["status"] == "sat":
        env_c = {f"p{i}": se.rebuild(f"p{i}", ty, kill["model"]) for i, (_, ty) in enumerate(fn.params)}
        mutated = ce.run_body(candidate, env_c)
        if mutated["outcome"] == "fault":
            return {"status": "killed", "rejected_by": ["checked_operation_failure"], "distinguishing_example": _values(env_c, fn, reveal)}
        verdict = ce.run_clauses(post, dict(env_c, r=mutated["value"]))
        if verdict["outcome"] != "accepted":
            return {"status": "killed", "rejected_by": [verdict["clause"]], "distinguishing_example": _values(env_c, fn, reveal)}
        return {"status": "inconclusive", "reason": "replay_mismatch"}
    if kill["status"] != "unsat":
        return {"status": "inconclusive", "reason": kill["status"]}
    same = se.conj(f"(= {orig_ok} {mut_ok})", se.implies(orig_ok, se.equal(orig_v, mut_v)))
    diff = solver.solve(se.script(decls, [pre, se.neg(same)] + extra, _bound_ranges(bounds)), decls)
    if diff["status"] == "unsat":
        return {"status": "equivalent_within_approved_domain_smt"}
    if diff["status"] == "sat":
        env_c = {f"p{i}": se.rebuild(f"p{i}", ty, diff["model"]) for i, (_, ty) in enumerate(fn.params)}
        if _differs(ce.run_body(fn.body, env_c), ce.run_body(candidate, env_c)):
            return {"status": "surviving_with_difference", "distinguishing_example": _values(env_c, fn, reveal)}
        return {"status": "inconclusive", "reason": "replay_mismatch"}
    return {"status": "inconclusive", "reason": diff["status"]}


def _tests(fn, candidate, scenarios):
    rejecting = []
    for sid, kind, env, result in scenarios:
        if kind != "expected_result" or ce.run_clauses(fn.requires, env)["outcome"] != "accepted":
            continue
        got = ce.run_body(candidate, env)
        if got["outcome"] != "value" or got["value"] != result:
            rejecting.append(sid)
    return rejecting


def _challenge(fn, post, accepted, scenarios, domain, reveal):
    """Challenge the specification itself, independently of any mutant."""
    out = {"scenarios": [], "branches": []}
    for sid, kind, env, result in scenarios:
        pre = ce.run_clauses(fn.requires, env)
        row = {"id": sid, "kind": kind, "precondition": pre}
        if kind == "excluded_input":
            row["finding"] = "excluded" if pre["outcome"] != "accepted" else "admitted_review_question"
        elif pre["outcome"] != "accepted":
            row["finding"] = "input_not_admitted"
        else:
            verdict = ce.run_clauses(post, dict(env, r=result))
            row["protected_postcondition"] = verdict
            if kind == "undesirable_result":
                row["finding"] = "allowed_review_question" if verdict["outcome"] == "accepted" else "rejected"
            else:
                body = ce.run_body(fn.body, env)
                row["finding"] = "allowed" if verdict["outcome"] == "accepted" else "rejected_review_question"
                row["original_matches"] = body.get("value") == result if body["outcome"] == "value" else False
        out["scenarios"].append(row)
    if domain["method"] != "enumerated":
        out["branches_status"] = "not_enumerated"
        return out
    seen, example = set(), {}
    for env in accepted:
        trace = set()
        ce.run_body(fn.body, env, trace)
        for entry in trace:
            if entry not in seen:
                seen.add(entry)
                example[entry] = _values(env, fn, reveal)
    for node in _walk(fn.body):
        if node.kind == "if":
            for arm in ("then", "else"):
                hit = (node.id, arm) in seen
                out["branches"].append({"if": node.id, "arm": arm,
                                        "reachability": "reachable" if hit else "unreachable_in_enumerated_domain",
                                        **({"example": example[(node.id, arm)]} if hit else {})})
    out["branches_status"] = "enumerated"
    out["original_rejected_inputs"] = sum(
        1 for env in accepted
        if (lambda b: b["outcome"] == "fault" or ce.run_clauses(post, dict(env, r=b["value"]))["outcome"] != "accepted")(ce.run_body(fn.body, env)))
    return out


def _missing(rows, spec):
    """Highest-value review questions first: survivors an independent test rejects."""
    out = []
    for row in rows:
        if row["status"] == "surviving_with_difference":
            tests = row.get("independent_tests_rejecting") or []
            rank = 0 if tests else 1
            note = f"rejected only by independent tests {tests}" if tests else "no protected clause or test distinguishes it"
            out.append((rank, row["id"], f"{row['id']} survives the protected set; {note}"))
    for item in spec["scenarios"]:
        if item.get("finding", "").endswith("review_question"):
            out.append((2, item["id"], f"scenario {item['id']}: {item['finding']}"))
    for branch in spec["branches"]:
        if branch["reachability"] != "reachable":
            out.append((3, branch["if"] + branch["arm"], f"branch {branch['arm']} of {branch['if']} is {branch['reachability']}"))
    return [text for _, _, text in sorted(out)] + ([f"review: {REVIEW_ISSUE}"] if out else [])
