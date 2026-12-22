"""Offline recount: all attempts divided by independent acceptances.

Structural violations (duplicated usage, warm work labelled cold, dropped
trials or attempts, an unverified build labelled accepted) raise
``EvidenceError``; they are never repaired. Counters that are missing for any
attempt stay ``unknown``; a ratio with zero acceptances is ``undefined``.
Provider receipts, estimates and tokenizer proxies are never summed together.
"""
from __future__ import annotations

import math
import random
import statistics

from .common import (ARMS, UNDEFINED, UNKNOWN, EvidenceError, evidence_label, is_hex64,
                     nonneg_int_or_none, require)
from .common import canonical, has_fixture_marker, parse, sha256
from .qualify import qualify
from .tasks import load_tasks

COUNTERS = ("requests", "tool_calls", "input_uncached", "cache_read", "cache_write", "output")
SOURCES = ("provider", "estimate", "tokenizer_proxy")
CONTEXT = ("source", "proof", "tools", "retrieved")
TRIAL_STATES = ("accepted", "rejected", "timeout", "excluded")
MUTANT_STATES = ("rejected", "accepted", "not_run")
BOOTSTRAP_SEED = 1004
BOOTSTRAP_RESAMPLES = 2000


def _sum_known(values):
    values = list(values)
    if not values or any(v is None for v in values):
        return UNKNOWN
    return sum(values)


def _ratio(total, accepted: int):
    if accepted == 0:
        return UNDEFINED
    if total == UNKNOWN:
        return UNKNOWN
    return round(total / accepted, 6)


def wilson(k: int, n: int) -> list | str:
    if n == 0:
        return UNDEFINED
    z = 1.959963984540054
    p = k / n
    den = 1 + z * z / n
    mid = (p + z * z / (2 * n)) / den
    half = z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n)) / den
    return [round(max(0.0, mid - half), 6), round(min(1.0, mid + half), 6)]


def bootstrap_mean_ci(diffs: list) -> list | str:
    """Deterministic percentile bootstrap; only Random.random() for portability."""
    n = len(diffs)
    if n < 2:
        return UNDEFINED
    rng = random.Random(BOOTSTRAP_SEED)
    means = sorted(sum(diffs[int(rng.random() * n)] for _ in range(n)) / n
                   for _ in range(BOOTSTRAP_RESAMPLES))
    return [round(means[int(0.025 * BOOTSTRAP_RESAMPLES)], 6),
            round(means[int(0.975 * BOOTSTRAP_RESAMPLES) - 1], 6)]


def _distribution(values):
    known = [v for v in values if v is not None]
    return {"n_known": len(known), "n_unknown": len(values) - len(known),
            "median": statistics.median(known) if known else UNKNOWN,
            "max": max(known) if known else UNKNOWN}


def _identity(value) -> bool:
    return type(value) is str and bool(value) and value == value.strip() and value.isprintable()


def _attempt_usage(att: dict, where: str, seen: set) -> dict:
    """{source: {counter: int|None}} for one attempt; None means not observed."""
    receipts = att.get("usage")
    require(isinstance(receipts, list), "usage_not_list", where)
    by_source: dict = {}
    for i, r in enumerate(receipts):
        require(type(r) is dict, "bad_usage_receipt", f"{where}.usage[{i}]")
        rid = r.get("receipt_id")
        require(_identity(rid), "usage_receipt_unidentified", f"{where}.usage[{i}]")
        require(rid not in seen, "duplicated_usage", rid)
        seen.add(rid)
        src = r.get("source")
        require(src in SOURCES, "unknown_usage_source", f"{rid}: {src!r}")
        acc = by_source.setdefault(src, {c: 0 for c in COUNTERS})
        for c in COUNTERS:
            v = nonneg_int_or_none(r.get(c), f"{rid}.{c}")
            acc[c] = None if v is None or acc[c] is None else acc[c] + v
    return {s: by_source.get(s, {c: None for c in COUNTERS}) for s in SOURCES}


def _attempt_accepted(att: dict, acceptance: list) -> bool:
    phases = att.get("phases") or {}
    return (not att.get("timed_out") and not att.get("protected_violations")
            and all((phases.get(s) or {}).get("status") == "pass" for s in acceptance))


def _validate_schedule(pre: dict, task_ids: set) -> dict:
    schedule = pre.get("schedule")
    require(isinstance(schedule, list) and schedule, "missing_schedule")
    blocks = {}
    for i, b in enumerate(schedule):
        require(type(b) is dict, "bad_schedule_block", str(i))
        key = (b.get("task"), b.get("pair"))
        require(type(key[0]) is str and key[0] in task_ids, "unknown_task", str(key[0]))
        require(type(key[1]) is int and key[1] > 0, "bad_schedule_pair", str(i))
        require(key not in blocks, "duplicate_schedule_block", repr(key))
        require(b.get("warmth") in ("cold", "warm"), "unknown_warmth", repr(key))
        require(b.get("first_arm") in ARMS, "unknown_first_arm", repr(key))
        blocks[key] = b
    for tid in sorted(task_ids):
        mine = [b for (t, _), b in blocks.items() if t == tid]
        require(mine, "task_not_scheduled", tid)
        firsts = [b["first_arm"] for b in mine]
        require(abs(firsts.count(ARMS[0]) - firsts.count(ARMS[1])) <= 1, "order_not_counterbalanced", tid)
        warmth = {b["warmth"] for b in mine}
        require(warmth == {"cold", "warm"}, "missing_warmth_condition", tid)
    return blocks


def recount(doc: dict, input_sha256: str | None = None, qualification: tuple | None = None,
            tasks_path=None, *, qualification_evidence: bytes | None = None) -> dict:
    tasks_doc, tasks_sha = load_tasks(tasks_path) if tasks_path else load_tasks()
    acceptance = tasks_doc["acceptance_steps"]
    protected = set(tasks_doc["protected_violations"])
    task_ids = {t["id"] for t in tasks_doc["tasks"]}
    require(isinstance(doc, dict) and doc.get("schema") == "semaprax.rattle-trials.v1", "wrong_trials_schema")
    evidence_class = doc.get("evidence_class")
    label = evidence_label(evidence_class)
    pre = doc.get("preregistration")
    require(type(pre) is dict, "preregistration_incomplete")
    for f in ("model", "effort", "prompt_sha256", "documentation_sha256", "max_attempts",
              "timeout_s", "sample_size_pairs_per_task", "acceptance_boundary"):
        require(f in pre, "preregistration_incomplete", f)
    for f in ("model", "effort"):
        require(type(pre[f]) is str and pre[f].strip(), "preregistration_incomplete", f)
    for f in ("max_attempts", "timeout_s", "sample_size_pairs_per_task"):
        require(type(pre[f]) is int and pre[f] > 0, f"bad_{f}")
    max_attempts = pre["max_attempts"]
    require(type(pre.get("authorized_real_trials", False)) is bool, "bad_trial_authorization")
    for f in ("prompt_sha256", "documentation_sha256"):
        require(type(pre[f]) is dict and set(pre[f]) == set(ARMS)
                and all(is_hex64(pre[f][a]) for a in ARMS), "preregistration_unpinned", f)
    boundary = pre["acceptance_boundary"]
    # A well-formed difference is retained in the comparative claim reasons.
    require(type(boundary) is dict and set(boundary) == set(ARMS)
            and all(type(steps) is list and all(s in tasks_doc["steps"] for s in steps)
                    and len(steps) == len(set(steps)) for steps in boundary.values()),
            "bad_acceptance_boundary")
    blocks = _validate_schedule(pre, task_ids)

    seen_receipts: set = set()
    trial_ids: set = set()
    trials: dict = {}
    require(type(doc.get("trials")) is list, "bad_trials")
    for i, t in enumerate(doc["trials"]):
        require(type(t) is dict, "bad_trial", str(i))
        key = (t.get("task"), t.get("arm"), t.get("pair"))
        tid = t.get("trial_id")
        require(_identity(tid), "bad_trial_id", str(i))
        require(type(key[0]) is str and key[1] in ARMS and type(key[2]) is int and key[2] > 0,
                "unscheduled_trial", tid)
        require(key not in trials, "duplicate_trial", repr(key))
        require(tid not in trial_ids, "duplicate_trial_id", tid)
        trial_ids.add(tid)
        require((key[0], key[2]) in blocks, "unscheduled_trial", repr(key))
        block = blocks[(key[0], key[2])]
        require(t.get("warmth") == block["warmth"], "warmth_differs_from_schedule", tid)
        expected_pos = 1 if key[1] == block["first_arm"] else 2
        require(type(t.get("order_position")) is int and t["order_position"] == expected_pos,
                "order_mismatch", tid)
        cache = t.get("cache_state_before")
        if t["warmth"] == "cold":
            require(cache == "empty", "warm_counted_as_cold", tid)
        else:
            require(cache == "populated", "cold_counted_as_warm", tid)
        status = t.get("status")
        require(status in TRIAL_STATES, "unknown_trial_status", tid)
        require(t.get("mutant_check") in MUTANT_STATES, "unknown_mutant_state", tid)
        attempts = t.get("attempts")
        require(type(attempts) is list and attempts and all(
            type(a) is dict and type(a.get("attempt")) is int and a["attempt"] == n
            for n, a in enumerate(attempts, 1)),
                "dropped_attempt", tid)
        require(len(attempts) <= max_attempts, "retry_budget_exceeded", tid)
        usage = []
        for a in attempts:
            where = f"{tid}#{a['attempt']}"
            require(type(a.get("timed_out", False)) is bool, "bad_attempt_timeout", where)
            nonneg_int_or_none(a.get("first_actionable_diagnostic_ms"), f"{where}.first_actionable_diagnostic_ms")
            context = a.get("context_tokens")
            require(context is None or (type(context) is dict and set(context) <= set(CONTEXT)),
                    "bad_context_tokens", where)
            viol = a.get("protected_violations", [])
            require(type(viol) is list and all(type(v) is str and v in protected for v in viol),
                    "unknown_protected_violation", where)
            phases = a.get("phases", {})
            require(type(phases) is dict, "bad_attempt_phases", where)
            for name, ph in phases.items():
                require(name in tasks_doc["steps"], "unknown_phase", f"{where}.{name}")
                require(type(ph) is dict, "bad_phase", f"{where}.{name}")
                require(ph.get("status") in ("pass", "fail", "timeout"), "unknown_phase_status", f"{where}.{name}")
                nonneg_int_or_none(ph.get("elapsed_ms"), f"{where}.{name}.elapsed_ms")
                nonneg_int_or_none(ph.get("peak_rss_kib"), f"{where}.{name}.peak_rss_kib")
            usage.append(_attempt_usage(a, where, seen_receipts))
        ok = [_attempt_accepted(a, acceptance) for a in attempts]
        require(not any(ok[:-1]), "attempt_after_acceptance", tid)
        if status == "accepted":
            require(ok[-1] and t["mutant_check"] == "rejected", "unverified_presented_as_verified", tid)
        elif status == "excluded":
            require(isinstance(t.get("exclusion_reason"), str) and t["exclusion_reason"],
                    "exclusion_without_reason", tid)
        else:
            require(not (ok[-1] and t["mutant_check"] == "rejected"), "acceptance_not_counted", tid)
            if status == "timeout":
                last = attempts[-1]
                require(last.get("timed_out") is True or any(
                    (p or {}).get("status") == "timeout" for p in (last.get("phases") or {}).values()),
                    "timeout_without_receipt", tid)
        trials[key] = dict(t, _usage=usage)

    missing = sorted(f"{task}/{arm}/pair{pair}" for (task, pair) in blocks for arm in ARMS
                     if (task, arm, pair) not in trials)
    require(not missing, "dropped_trial", ", ".join(missing))

    cells = []
    for task in sorted(task_ids):
        for arm in ARMS:
            mine = [t for (tk, a, _), t in sorted(trials.items(), key=lambda kv: kv[0][2])
                    if tk == task and a == arm]
            attempts = [a for t in mine for a in t["attempts"]]
            usage = [u for t in mine for u in t["_usage"]]
            accepted = sum(t["status"] == "accepted" for t in mine)
            counts = {s: sum(t["status"] == s for t in mine) for s in TRIAL_STATES}
            scored = len(mine) - counts["excluded"]
            totals = {s: {c: _sum_known(u[s][c] for u in usage) for c in COUNTERS} for s in SOURCES}
            proof = _sum_known(nonneg_int_or_none(a.get("proof_invocations"), "proof_invocations")
                               for a in attempts)
            context = {k: _sum_known(nonneg_int_or_none((a.get("context_tokens") or {}).get(k),
                                                         f"context_tokens.{k}") for a in attempts)
                       for k in CONTEXT}
            full = [((a.get("phases") or {}).get("full_verification") or {}).get("elapsed_ms") for a in attempts]
            rss = []
            for a in attempts:  # an attempt's peak is unknown unless every phase reported one
                vals = [p.get("peak_rss_kib") for p in (a.get("phases") or {}).values()]
                rss.append(None if not vals or None in vals else max(vals))
            cells.append({
                "task": task, "arm": arm, "trials": len(mine), "attempts": len(attempts),
                "independent_acceptances": accepted, "outcomes": counts,
                "success_rate": round(accepted / scored, 6) if scored else UNDEFINED,
                "success_rate_wilson95": wilson(accepted, scored),
                "by_warmth": {w: {"trials": sum(t["warmth"] == w for t in mine),
                                  "accepted": sum(t["warmth"] == w and t["status"] == "accepted" for t in mine)}
                              for w in ("cold", "warm")},
                "totals_all_attempts": totals,
                "per_independent_acceptance": {s: {c: _ratio(v, accepted) for c, v in totals[s].items()}
                                               for s in SOURCES},
                "proof_invocations": {"total": proof, "per_acceptance": _ratio(proof, accepted)},
                "context_tokens": context,
                "first_actionable_diagnostic_ms": _distribution(
                    [a.get("first_actionable_diagnostic_ms") for a in attempts]),
                "full_verification_ms": _distribution(full),
                "peak_rss_kib": _distribution(rss),
            })

    pairs = []
    for (task, pair) in sorted(blocks):
        s, r = trials[(task, ARMS[0], pair)], trials[(task, ARMS[1], pair)]
        row = {"task": task, "pair": pair, "warmth": blocks[(task, pair)]["warmth"]}
        if "excluded" in (s["status"], r["status"]):
            row["excluded"] = True
        else:
            row["accepted_difference"] = int(s["status"] == "accepted") - int(r["status"] == "accepted")
            row["provider_difference"] = {}
            for c in COUNTERS:
                vs = _sum_known(u["provider"][c] for u in s["_usage"])
                vr = _sum_known(u["provider"][c] for u in r["_usage"])
                row["provider_difference"][c] = UNKNOWN if UNKNOWN in (vs, vr) else vs - vr
        pairs.append(row)
    scored_pairs = [p for p in pairs if not p.get("excluded")]
    acc_diffs = [p["accepted_difference"] for p in scored_pairs]
    summary = {"pairs_scored": len(scored_pairs), "pairs_excluded": len(pairs) - len(scored_pairs),
               "accepted_difference_mean": round(sum(acc_diffs) / len(acc_diffs), 6) if acc_diffs else UNDEFINED,
               "accepted_difference_ci95": bootstrap_mean_ci(acc_diffs), "provider_difference": {}}
    for c in COUNTERS:
        d = [p["provider_difference"][c] for p in scored_pairs if p["provider_difference"][c] != UNKNOWN]
        summary["provider_difference"][c] = {
            "n": len(d), "n_unknown": len(scored_pairs) - len(d),
            "mean": round(sum(d) / len(d), 6) if d else UNDEFINED, "ci95": bootstrap_mean_ci(d)}

    reasons = []
    if evidence_class != "real":
        reasons.append("fixture_evidence")
    elif has_fixture_marker(doc):
        reasons.append("fixture_marker_on_real_trials")
    if pre.get("authorized_real_trials") is not True:
        reasons.append("real_trials_not_authorized")
    boundary = pre["acceptance_boundary"]
    if not (boundary.get(ARMS[0]) == boundary.get(ARMS[1]) and set(acceptance) <= set(boundary.get(ARMS[0]) or [])):
        reasons.append("acceptance_boundaries_not_equivalent")
    n_pairs = pre["sample_size_pairs_per_task"]
    for task in sorted(task_ids):
        if sum(1 for (t, _) in blocks if t == task) != n_pairs:
            reasons.append(f"sample_size_not_met:{task}")
    bindings = {}
    if qualification is None:
        reasons.append("qualification_report_missing")
    else:
        require(type(qualification) is tuple and len(qualification) == 2
                and type(qualification[0]) is dict, "bad_qualification_report")
        report, q_sha = qualification
        if (not is_hex64(q_sha) or doc.get("qualification_report_sha256") != q_sha
                or sha256(canonical(report)) != q_sha):
            reasons.append("qualification_report_digest_mismatch")
        else:
            bindings["qualification_report_sha256"] = q_sha
        if report.get("scoring_admitted") is not True:
            reasons.append("tasks_not_qualified_on_real_evidence")
        if qualification_evidence is None:
            reasons.append("qualification_evidence_missing")
        else:
            require(type(qualification_evidence) is bytes, "bad_qualification_evidence")
            raw_sha = sha256(qualification_evidence)
            raw = parse(qualification_evidence)
            require(type(raw) is dict, "bad_qualification_evidence")
            fresh = qualify(raw, raw_sha, tasks_path=tasks_path)
            bindings["qualification_evidence_sha256"] = raw_sha
            if (not fresh["scoring_admitted"] or fresh["inputs"]["tasks_sha256"] != tasks_sha
                    or canonical(report) != canonical(fresh)):
                reasons.append("qualification_replay_mismatch")
    return {
        "schema": "semaprax.rattle-recount.v1",
        "evidence_class": evidence_class,
        "evidence_label": label,
        "inputs": {"trials_sha256": input_sha256, "tasks_sha256": tasks_sha, **bindings},
        "accounting_rule": "sum over every retained attempt of every trial, including failed, "
                           "timed-out and excluded trials, divided by independent acceptances",
        "cells": cells,
        "pairs": pairs,
        "paired_summary": summary,
        "timeouts": sorted(t["trial_id"] for t in trials.values() if t["status"] == "timeout"),
        "exclusions": sorted([t["trial_id"], t["exclusion_reason"]] for t in trials.values()
                             if t["status"] == "excluded"),
        "comparative_claim": {"admitted": not reasons, "reasons": reasons},
    }


__all__ = ["recount", "wilson", "bootstrap_mean_ci", "EvidenceError"]
