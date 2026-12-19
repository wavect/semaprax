"""Lane admission and paired-task qualification from per-arm receipts.

Missing evidence never qualifies: an absent environment receipt makes both
lanes unavailable, an absent arm record makes the arm unqualified, and a
common property whose meaning differs from the frozen meaning refuses the
comparison for that task.
"""
from __future__ import annotations

import posixpath

from .common import (ARMS, RATTLE_COMMIT, EvidenceError, evidence_label, is_hex40,
                     is_hex64, require)
from .tasks import load_tasks, spec_check

STEP_STATES = ("pass", "fail", "timeout", "not_run")
COLUMN_STATES = ("pass", "fail", "unknown")


def check_environment(env: dict | None, steps: list[str]) -> dict:
    if env is None:
        return {arm: {"status": "unavailable", "reasons": ["no_environment_receipt"]} for arm in ARMS}
    shared: list[str] = []
    worker = env.get("worker") or {}
    if worker.get("arch") != "x86_64":
        shared.append("worker_not_x86_64")
    if worker.get("os") != "linux":
        shared.append("worker_not_linux")
    if worker.get("disposable") is not True:
        shared.append("worker_not_disposable")
    if worker.get("provisioned_explicitly") is not True:
        shared.append("worker_not_explicitly_provisioned")
    if env.get("network_during_evaluation") != "disabled":
        shared.append("network_not_disabled")
    if env.get("credentials_present") is not False:
        shared.append("credentials_not_excluded")
    if env.get("rattle_commit") != RATTLE_COMMIT:
        shared.append("rattle_commit_unpinned")
    if not is_hex40(env.get("semaprax_commit")):
        shared.append("semaprax_commit_unpinned")
    hw = env.get("hardware") or {}
    if not (isinstance(hw.get("cpu"), str) and hw["cpu"] and isinstance(hw.get("memory_bytes"), int)):
        shared.append("hardware_unrecorded")
    if not (isinstance(env.get("containment"), str) and env["containment"]):
        shared.append("containment_unrecorded")
    inputs = env.get("reviewed_inputs_sha256")
    if not (isinstance(inputs, list) and inputs and all(is_hex64(d) for d in inputs)):
        shared.append("reviewed_inputs_unpinned")
    caches = env.get("caches") or {}
    paths = [caches.get(arm) for arm in ARMS]
    if all(isinstance(p, str) and p.startswith("/") for p in paths):
        a, b = (posixpath.normpath(p) + "/" for p in paths)
        if a.startswith(b) or b.startswith(a):
            shared.append("caches_not_isolated")
    lanes = {}
    for arm in ARMS:
        reasons = list(shared)
        if not (isinstance(caches.get(arm), str) and caches[arm].startswith("/")):
            reasons.append("cache_unrecorded")
        flags = (env.get("flags") or {}).get(arm)
        if not (isinstance(flags, list) and all(isinstance(f, str) for f in flags)):
            reasons.append("flags_unrecorded")
        tools = (env.get("proof_tools") or {}).get(arm)
        if not (isinstance(tools, dict) and tools and all(isinstance(v, str) and v for v in tools.values())):
            reasons.append("proof_tools_unrecorded")
        commands = (env.get("commands") or {}).get(arm) or {}
        for step in steps:
            argv = commands.get(step)
            if not (isinstance(argv, list) and argv and all(isinstance(a, str) and a for a in argv)):
                reasons.append(f"command_unrecorded:{step}")
        prereq = (env.get("prerequisites") or {}).get(arm)
        if prereq != "ok":
            reasons.append(f"prerequisites:{prereq if isinstance(prereq, str) else 'unrecorded'}")
        lanes[arm] = {"status": "unavailable" if reasons else "available", "reasons": reasons}
    return lanes


def _arm(task: dict, record: dict | None, steps: list[str], acceptance: list[str]) -> tuple[dict, list[str]]:
    """Return the arm verdict and any property-meaning mismatches."""
    if record is None:
        return {"status": "unqualified", "reasons": ["missing_arm_evidence"],
                "columns": {"common_properties": "unknown", "artifact_assurance": "unknown"}}, []
    reasons: list[str] = []
    if not is_hex64(record.get("reference_sha256")):
        reasons.append("missing_reference_solution")
    if not is_hex64(record.get("frozen_surface_sha256")):
        reasons.append("missing_frozen_surface")
    rec_steps = record.get("steps") or {}
    for step in steps:
        state = rec_steps.get(step, "not_run")
        require(state in STEP_STATES, "unknown_step_state", f"{task['id']}:{step}={state!r}")
        if step in acceptance and state != "pass":
            reasons.append(f"{step}:{state}")
    if rec_steps.get("focused_check") == "pass" and rec_steps.get("full_verification") != "pass":
        reasons.append("development_check_only")
    hidden = record.get("hidden_cases") or {}
    if hidden.get("total") != len(task["hidden_cases"]):
        reasons.append("omitted_case")
    elif hidden.get("passed") != hidden.get("total"):
        reasons.append("hidden_case_failed")
    mutants = record.get("mutants") or {}
    for name in task["seeded_mutants"]:
        state = mutants.get(name, "not_run")
        if state != "rejected":
            reasons.append(f"mutant_{state}:{name}")
    columns = {}
    for col in ("common_properties", "artifact_assurance"):
        state = (record.get("columns") or {}).get(col, "unknown")
        require(state in COLUMN_STATES, "unknown_column_state", f"{task['id']}:{col}={state!r}")
        columns[col] = state
        if state != "pass":
            reasons.append(f"column_{state}:{col}")
    meanings = record.get("property_meanings") or {}
    mismatched = sorted(p for p, m in task["common_properties"].items() if meanings.get(p) != m)
    mismatched += sorted(p for p in meanings if p not in task["common_properties"])
    reasons += [f"property_meaning_mismatch:{p}" for p in mismatched]
    return {"status": "unqualified" if reasons else "qualified", "reasons": reasons,
            "columns": columns}, mismatched


def qualify(evidence: dict | None, evidence_sha256: str | None = None, tasks_path=None) -> dict:
    doc, tasks_sha = load_tasks(tasks_path) if tasks_path else load_tasks()
    steps, acceptance = doc["steps"], doc["acceptance_steps"]
    evidence_class = "fixture"
    arms_doc: dict = {}
    env = None
    if evidence is not None:
        require(isinstance(evidence, dict) and evidence.get("schema") == "semaprax.rattle-qualification.v1",
                "wrong_qualification_schema")
        evidence_class = evidence.get("evidence_class")
        evidence_label(evidence_class)
        env = evidence.get("environment")
        arms_doc = evidence.get("arms") or {}
        known = {t["id"] for t in doc["tasks"]}
        unknown = sorted(set(arms_doc) - known)
        require(not unknown, "unknown_task", ", ".join(unknown))
    lanes = check_environment(env, steps)
    out_tasks = []
    for task in doc["tasks"]:
        spec = spec_check(task)
        arms, refused = {}, set()
        for arm in ARMS:
            record = (arms_doc.get(task["id"]) or {}).get(arm)
            verdict, mismatched = _arm(task, record, steps, acceptance)
            refused.update(mismatched)
            if lanes[arm]["status"] != "available":
                verdict = dict(verdict, status="unavailable")
            arms[arm] = verdict
        if refused:
            status = "refused"
        elif any(a["status"] == "unavailable" for a in arms.values()):
            status = "unavailable"
        elif any(a["status"] != "qualified" for a in arms.values()):
            status = "unqualified"
        else:
            status = "qualified"
        out_tasks.append({"id": task["id"], "kind": task["kind"], "spec": spec, "arms": arms,
                          "refused_properties": sorted(refused), "status": status})
    all_qualified = all(t["status"] == "qualified" for t in out_tasks)
    return {
        "schema": "semaprax.rattle-qualification-report.v1",
        "evidence_class": evidence_class,
        "evidence_label": evidence_label(evidence_class) if evidence is not None
        else "NO EVIDENCE: spec-level task checks only",
        "inputs": {"tasks_sha256": tasks_sha, "evidence_sha256": evidence_sha256},
        "lanes": lanes,
        "tasks": out_tasks,
        "all_tasks_qualified": all_qualified,
        "scoring_admitted": all_qualified and evidence_class == "real",
    }


__all__ = ["check_environment", "qualify", "EvidenceError"]
