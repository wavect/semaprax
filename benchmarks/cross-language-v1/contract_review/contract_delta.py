"""Semantic contract difference for one stable function with an unchanged signature.

Valid inputs are those for which every `requires` clause evaluates, in order,
without a checked fault to true. Each query asks the solver for a concrete
difference; every `sat` model is replayed by `checked_eval` before it is
reported. Result witnesses are specification witnesses: a result one contract
admits and the other excludes, which neither implementation need produce.
"""

import hashlib
import itertools

import checked_eval as ce
import smt_encode as se
from graph_ir import BOOL, Record, Unsupported, render, shape_digest, type_key

# name -> (needs result, vacuous unless domain, replay expectation)
QUERIES = (
    ("inputs.lost.rejected", False, "old", {"old_pre": "accepted", "new_pre": "rejected"}),
    ("inputs.lost.fault", False, "old", {"old_pre": "accepted", "new_pre": "fault"}),
    ("inputs.gained.rejected", False, "new", {"new_pre": "accepted", "old_pre": "rejected"}),
    ("inputs.gained.fault", False, "new", {"new_pre": "accepted", "old_pre": "fault"}),
    ("exclusions.now_fault", False, None, {"old_pre": "rejected", "new_pre": "fault"}),
    ("exclusions.no_longer_fault", False, None, {"old_pre": "fault", "new_pre": "rejected"}),
    ("results.newly_allowed.rejected", True, "common",
     {"old_pre": "accepted", "new_pre": "accepted", "new_post": "accepted", "old_post": "rejected"}),
    ("results.newly_allowed.fault", True, "common",
     {"old_pre": "accepted", "new_pre": "accepted", "new_post": "accepted", "old_post": "fault"}),
    ("results.lost.rejected", True, "common",
     {"old_pre": "accepted", "new_pre": "accepted", "old_post": "accepted", "new_post": "rejected"}),
    ("results.lost.fault", True, "common",
     {"old_pre": "accepted", "new_pre": "accepted", "old_post": "accepted", "new_post": "fault"}),
)
INCONCLUSIVE = ("unknown", "timeout", "replay_mismatch", "solver_failure", "not_provisioned", "unestablished_domain")


def digest(domain, data):
    return "sha256:" + hashlib.sha256(domain.encode() + b"\0" + len(data).to_bytes(8, "little") + data).hexdigest()


def render_value(value):
    if isinstance(value, bool):
        return value
    if isinstance(value, int):
        return str(value)
    return {k: render_value(v) for k, v in value.items()}


def _signature(fn):
    return {"params": [[n, type_key(t)] for n, t in fn.params],
            "result": type_key(fn.ret) if fn.ret is not None else None}


def _clause_view(fn, entry, label):
    if entry is None:
        return None
    slot, expr = entry
    return {"slot": slot, "expression": expr.id, "text": render(expr, fn.names()),
            "projection_sha256": shape_digest(expr), "source": f"{label}#{slot}"}


def structural(old, new, labels):
    rows = []
    for phase in ("requires", "ensures"):
        a, b = getattr(old, phase), getattr(new, phase)
        for k in range(max(len(a), len(b))):
            va = _clause_view(old, a[k] if k < len(a) else None, labels[0])
            vb = _clause_view(new, b[k] if k < len(b) else None, labels[1])
            same = va is not None and vb is not None and va["projection_sha256"] == vb["projection_sha256"]
            rows.append({"slot": f"{phase}.{k}", "old": va, "new": vb,
                         "change": "unchanged" if same else "added" if va is None else "removed" if vb is None else "changed"})
    return {"clauses": rows, "dependencies": {"old": [], "new": [], "profile": "call_free_subset"},
            "protected_dependencies": []}


def _outcomes(old, new, env):
    out = {"old_pre": ce.run_clauses(old.requires, env), "new_pre": ce.run_clauses(new.requires, env)}
    if "r" in env:
        out["old_post"] = ce.run_clauses(old.ensures, env)
        out["new_post"] = ce.run_clauses(new.ensures, env)
    return out


def _witness(old, new, env, outcomes, needs_result, reveal):
    values = "redacted"
    if reveal:
        values = {"params": {n: render_value(env[f"p{i}"]) for i, (n, _) in enumerate(old.params)}}
        if needs_result:
            values["result"] = render_value(env["r"])
    return {"label": "specification_witness" if needs_result else "input_witness",
            "values": values, "replay": outcomes}


def _run(solver, text, decls):
    if solver is None:
        return {"status": "not_provisioned"}
    return solver.solve(text, decls)


def _map_status(status):
    return {"unsat": "established_none", "unknown": "unknown", "timeout": "timeout",
            "not_provisioned": "not_provisioned"}.get(status, "solver_failure")


def analyze(old, new, solver, labels=("old", "new"), reveal=False, finite_bound=None):
    report = {"function": old.id, "structural": structural(old, new, labels)}
    if _signature(old) != _signature(new):
        report.update(status="unsupported", reason="signature_changed",
                      signature={"old": _signature(old), "new": _signature(new)})
        return report
    report["signature"] = _signature(old)
    pdecls, penv = [], {}
    for i, (_, ty) in enumerate(old.params):
        penv[f"p{i}"] = se.leaves(f"p{i}", ty, pdecls)
    rdecls, renv = list(pdecls), dict(penv)
    if old.ret is not None and (old.ensures or new.ensures):
        renv["r"] = se.leaves("r", old.ret, rdecls)
    enc = se.Encoder()
    try:
        pre_o, pre_n = enc.clauses(old.requires, penv), enc.clauses(new.requires, penv)
        post_o, post_n = enc.clauses(old.ensures, renv), enc.clauses(new.ensures, renv)
    except Unsupported as exc:
        report.update(status="unsupported", reason=exc.reason)
        return report
    acc_o, acc_n = se.accepted(pre_o), se.accepted(pre_n)
    formulas = {
        "inputs.lost.rejected": [acc_o, se.rejected(pre_n)],
        "inputs.lost.fault": [acc_o, se.faulted(pre_n)],
        "inputs.gained.rejected": [acc_n, se.rejected(pre_o)],
        "inputs.gained.fault": [acc_n, se.faulted(pre_o)],
        "exclusions.now_fault": [se.rejected(pre_o), se.faulted(pre_n)],
        "exclusions.no_longer_fault": [se.faulted(pre_o), se.rejected(pre_n)],
        "results.newly_allowed.rejected": [acc_o, acc_n, se.accepted(post_n), se.rejected(post_o)],
        "results.newly_allowed.fault": [acc_o, acc_n, se.accepted(post_n), se.faulted(post_o)],
        "results.lost.rejected": [acc_o, acc_n, se.accepted(post_o), se.rejected(post_n)],
        "results.lost.fault": [acc_o, acc_n, se.accepted(post_o), se.faulted(post_n)],
    }

    def env_from(model, decls):
        env = {f"p{i}": se.rebuild(f"p{i}", ty, model) for i, (_, ty) in enumerate(old.params)}
        if decls is rdecls and "r" in renv:
            env["r"] = se.rebuild("r", old.ret, model)
        return env

    def ask(name, assertions, decls, expect, needs_result):
        try:
            text = se.script(decls, assertions)
        except Unsupported as exc:
            return {"query": name, "outcome": "unsupported", "reason": exc.reason}
        row = {"query": name, "script_sha256": digest("semaprax.contract-review.smt.v1", text.encode())}
        answer = _run(solver, text, decls)
        row["solver_status"] = answer["status"]
        if answer["status"] != "sat":
            row["outcome"] = _map_status(answer["status"])
            return row
        env = env_from(answer["model"], decls)
        outcomes = _outcomes(old, new, env)
        ok = all(outcomes[k]["outcome"] == v for k, v in expect.items())
        row["outcome"] = "witness" if ok else "replay_mismatch"
        if ok:
            row["witness"] = _witness(old, new, env, {k: outcomes[k] for k in expect}, needs_result, reveal)
        return row

    domains = {}
    for name, assertions, expect in (("old", [acc_o], {"old_pre": "accepted"}),
                                     ("new", [acc_n], {"new_pre": "accepted"}),
                                     ("common", [acc_o, acc_n], {"old_pre": "accepted", "new_pre": "accepted"})):
        row = ask(f"domain.{name}", assertions, pdecls, expect, False)
        row["domain"] = {"witness": "nonempty", "established_none": "empty"}.get(row["outcome"], "unestablished")
        domains[name] = row
    rows = []
    for name, needs_result, gate, expect in QUERIES:
        if needs_result and "r" not in renv:
            rows.append({"query": name, "outcome": "not_applicable", "reason": "no_postconditions"})
            continue
        state = domains[gate]["domain"] if gate else "nonempty"
        if state == "empty":
            rows.append({"query": name, "outcome": "vacuous", "reason": f"{gate}_domain_empty"})
        elif state == "unestablished":
            rows.append({"query": name, "outcome": "unestablished_domain", "reason": f"{gate}_domain_{domains[gate]['outcome']}"})
        else:
            rows.append(ask(name, formulas[name], rdecls if needs_result else pdecls, expect, needs_result))
    report["domains"] = domains
    report["queries"] = rows
    outcomes = [r["outcome"] for r in rows]
    if any(o == "witness" for o in outcomes):
        status = "different"
    elif "unsupported" in outcomes:
        status = "unsupported"
    elif any(o in INCONCLUSIVE for o in outcomes):
        status = "inconclusive"
    elif any(o == "vacuous" for o in outcomes):
        status = "vacuous"
    else:
        status = "equivalent_established"
    if finite_bound is not None:
        report["finite_cross_check"] = finite_check(old, new, finite_bound, "r" in renv)
        contradictions = _contradictions(report)
        report["finite_cross_check"]["contradictions"] = contradictions
        if contradictions:
            status = "inconsistent"
    report["status"] = status
    report["explanation"] = explain(old, new, report)
    return report


def _leaf_values(ty, bound):
    if ty == BOOL:
        return [False, True]
    lo, hi = ce.bounds(ty)
    return list(range(max(lo, -bound), min(hi, bound) + 1))


def _domain(ty, bound):
    """All values of `ty` with every integer leaf in [-bound, bound]."""
    if isinstance(ty, Record):
        fields = [(fid, _domain(fty, bound)) for fid, _, fty in ty.fields]
        return [dict(zip([f for f, _ in fields], combo)) for combo in itertools.product(*(d for _, d in fields))]
    return _leaf_values(ty, bound)


def finite_check(old, new, bound, with_results, cap=200_000):
    """Exhaustive independent enumeration over a small explicit subdomain."""
    if not isinstance(bound, int) or not 0 <= bound <= 1000:
        raise ValueError("finite bound must be 0..1000")
    # Check the Cartesian size before allocating even one record domain.
    def cardinality(ty):
        if isinstance(ty, Record):
            n = 1
            for _, _, child in ty.fields:
                n *= cardinality(child)
                if n > cap:
                    return cap + 1
            return n
        return len(_leaf_values(ty, bound))

    size = 1
    for _, ty in old.params:
        size *= cardinality(ty)
    domains = [] if size > cap else [_domain(ty, bound) for _, ty in old.params]
    out = {"bound": bound, "inputs": size}
    if size > cap:
        out["status"] = "skipped_capacity"
        return out
    counts = dict.fromkeys(["domain.old", "domain.new", "domain.common"] + [q[0] for q in QUERIES], 0)
    common = []
    for combo in itertools.product(*domains):
        env = {f"p{i}": v for i, v in enumerate(combo)}
        o = _outcomes(old, new, env)
        a, b = o["old_pre"]["outcome"], o["new_pre"]["outcome"]
        counts["domain.old"] += a == "accepted"
        counts["domain.new"] += b == "accepted"
        if a == b == "accepted":
            counts["domain.common"] += 1
            common.append(env)
        for name, needs_result, _, expect in QUERIES:
            if not needs_result and all(o[k]["outcome"] == v for k, v in expect.items()):
                counts[name] += 1
    out["status"] = "enumerated"
    if with_results:
        if max(1, len(common)) * cardinality(old.ret) > cap:
            out["results_status"] = "skipped_capacity"
        else:
            results = _domain(old.ret, bound)
            out["results_status"] = "enumerated"
            for env in common:
                for value in results:
                    o = _outcomes(old, new, dict(env, r=value))
                    for name, needs_result, _, expect in QUERIES:
                        if needs_result and all(o[k]["outcome"] == v for k, v in expect.items()):
                            counts[name] += 1
    out["counts"] = counts
    return out


def _contradictions(report):
    check = report["finite_cross_check"]
    if check.get("status") != "enumerated":
        return []
    found = []
    rows = list(report["domains"].values()) + report["queries"]
    for row in rows:
        name = row["query"]
        if name.startswith("results.") and check.get("results_status") != "enumerated":
            continue
        if row["outcome"] in ("established_none", "vacuous") and check["counts"].get(name, 0) > 0:
            found.append(name)
    return found


def explain(old, new, report):
    lines = []
    for row in report["structural"]["clauses"]:
        if row["change"] != "unchanged":
            before = f"`{row['old']['text']}`" if row["old"] else "(absent)"
            after = f"`{row['new']['text']}`" if row["new"] else "(absent)"
            lines.append(f"{row['slot']} {row['change']}: {before} -> {after}")
    for name, row in report["domains"].items():
        if row["domain"] != "nonempty":
            lines.append(f"{name} precondition domain is {row['domain']} ({row['outcome']})")
    for row in report["queries"]:
        if row["outcome"] != "witness":
            continue
        replay = row["witness"]["replay"]
        parts = []
        for key in sorted(replay):
            item = replay[key]
            if item["outcome"] == "rejected":
                parts.append(f"{key} rejects at {item['clause']} (Boolean false)")
            elif item["outcome"] == "fault":
                parts.append(f"{key} faults at {item['clause']} ({item['fault']} in {item['expression']})")
        note = "; specification witness: may be unreachable in either implementation" if row["witness"]["label"] == "specification_witness" else ""
        lines.append(f"{row['query']}: " + ", ".join(parts) + note)
    return lines
