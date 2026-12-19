"""External monotonic timing of edit-to-feedback milestones.

``timed_run`` executes exactly one explicit argv with an explicit environment
(nothing is inherited) and timestamps the first stream line matching each
milestone pattern. ``summarize`` turns retained raw samples into per-milestone
distributions; ``resolve_sequence`` applies stale-result and publishability
rules. Timing never enters a canonical artifact; it lives only in these
reports.
"""
from __future__ import annotations

import hashlib
import os
import re
import statistics
import subprocess
import sys
import threading
import time

from .common import EvidenceError, evidence_label, require

ROUTES = ("cold_cli", "retained_service", "selected_law_daemon")
PROJECTS = ("tiny-scalar", "many-caller", "multi-file-app")
EDITS = ("comment_only", "unrelated_body", "shared_helper", "contract", "malformed", "repaired",
         "rapid_second_edit")
WARMTH = ("setup", "cold", "warmup", "warm")
MILESTONES = ("first_useful_diagnostic", "selected_goal_disposition", "complete_policy_decision",
              "executable_available", "first_independent_check")
COMPONENTS = ("initialization", "request_serialization") + MILESTONES
MIN_WARM_SAMPLES = 30
GOAL_US = 100_000


def timed_run(argv: list, *, cwd: str, env: dict, timeout_s: float, milestones: dict,
              stdin: bytes | None = None) -> dict:
    require(isinstance(argv, list) and argv and all(isinstance(a, str) for a in argv), "argv_not_explicit")
    require(os.path.isabs(argv[0]), "argv0_not_absolute", argv[0])
    require(os.path.isabs(cwd) and os.path.isdir(cwd), "cwd_not_absolute_directory", cwd)
    require(isinstance(env, dict) and all(isinstance(k, str) and isinstance(v, str) for k, v in env.items()),
            "env_not_explicit")
    require(isinstance(timeout_s, (int, float)) and timeout_s > 0, "timeout_required")
    require(set(milestones) <= set(MILESTONES), "unknown_milestone", ",".join(sorted(milestones)))
    require(hasattr(os, "wait4"), "wait4_unavailable", "peak memory needs os.wait4")
    patterns = {k: re.compile(v.encode() if isinstance(v, str) else v) for k, v in milestones.items()}
    hits: dict = {k: None for k in patterns}
    lock = threading.Lock()
    digests = {"stdout": hashlib.sha256(), "stderr": hashlib.sha256()}
    sizes = {"stdout": 0, "stderr": 0}

    start = time.monotonic_ns()
    proc = subprocess.Popen(argv, cwd=cwd, env=env, close_fds=True,
                            stdin=subprocess.PIPE if stdin is not None else subprocess.DEVNULL,
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE)

    def reader(name, stream):
        for line in iter(stream.readline, b""):
            now = time.monotonic_ns()
            digests[name].update(line)
            sizes[name] += len(line)
            with lock:
                for key, pat in patterns.items():
                    if hits[key] is None and pat.search(line):
                        hits[key] = (now - start) // 1000

    threads = [threading.Thread(target=reader, args=(n, getattr(proc, n)), daemon=True)
               for n in ("stdout", "stderr")]
    for t in threads:
        t.start()
    if stdin is not None:
        try:
            proc.stdin.write(stdin)
        except BrokenPipeError:
            pass
        proc.stdin.close()
    timed_out = threading.Event()

    def kill():
        timed_out.set()
        proc.kill()

    timer = threading.Timer(timeout_s, kill)
    timer.start()
    _, status, usage = os.wait4(proc.pid, 0)
    end = time.monotonic_ns()
    timer.cancel()
    proc.returncode = os.waitstatus_to_exitcode(status)
    for t in threads:
        t.join(timeout=5)
    streams_complete = not any(t.is_alive() for t in threads)
    if streams_complete:
        proc.stdout.close()
        proc.stderr.close()
    rss = usage.ru_maxrss // 1024 if sys.platform == "darwin" else usage.ru_maxrss
    return {
        "exit_code": None if timed_out.is_set() else proc.returncode,
        "timed_out": timed_out.is_set(),
        "elapsed_us": (end - start) // 1000,
        "milestones_us": dict(hits),  # None: the pattern never appeared
        "peak_rss_kib": rss,
        "streams_complete": streams_complete,
        "stdout_sha256": digests["stdout"].hexdigest(), "stdout_bytes": sizes["stdout"],
        "stderr_sha256": digests["stderr"].hexdigest(), "stderr_bytes": sizes["stderr"],
    }


def nearest_rank(sorted_values: list, percent: int):
    """Nearest-rank percentile in exact integer arithmetic."""
    return sorted_values[max(0, (percent * len(sorted_values) + 99) // 100 - 1)]


def _component_stats(values: list, warmth: str) -> dict:
    for v in values:
        require(v is None or (isinstance(v, int) and not isinstance(v, bool) and v >= 0),
                "bad_sample_value", repr(v))
    known = sorted(v for v in values if v is not None)
    out = {"n": len(values), "n_unknown": len(values) - len(known)}
    if not known:
        return dict(out, status="no_observation")
    out.update(p50_us=nearest_rank(known, 50), p95_us=nearest_rank(known, 95),
               min_us=known[0], max_us=known[-1],
               goal_100ms_met=f"{sum(v <= GOAL_US for v in known)}/{len(values)}")
    if warmth == "warm" and len(known) < MIN_WARM_SAMPLES:
        return dict(out, status="insufficient_samples")
    if warmth == "warm":
        med = statistics.median(known)
        mad = statistics.median(abs(v - med) for v in known)
        out["regression_budget_us"] = int(out["p95_us"] + 3 * 1.4826 * mad)
    return dict(out, status="ok")


def resolve_sequence(seq: dict) -> dict:
    """Keep only a result for the latest submitted edit; stale results are dropped."""
    sid = seq.get("id")
    events = seq.get("events") or []
    require(all(isinstance(e.get("t_us"), int) for e in events), "event_time_missing", sid)
    require([e["t_us"] for e in events] == sorted(e["t_us"] for e in events), "events_out_of_order", sid)
    submitted: list = []
    current, dropped = {}, []
    for e in events:
        require(isinstance(e.get("generation"), int), "event_generation_missing", sid)
        if e.get("kind") == "edit":
            require(not submitted or e["generation"] > submitted[-1], "edit_generation_not_increasing", sid)
            submitted.append(e["generation"])
        elif e.get("kind") == "result":
            require(e.get("generation") in submitted, "result_before_edit", sid)
            current.setdefault(e["generation"], []).append(e)
        else:
            raise EvidenceError("unknown_event", f"{sid}: {e.get('kind')!r}")
    require(submitted, "sequence_without_edit", sid)
    latest = submitted[-1]
    for gen, results in current.items():
        if gen != latest:
            dropped += [{"generation": gen, "t_us": r["t_us"]} for r in results]
    finals = current.get(latest, [])
    require(len(finals) <= 1, "duplicate_result_for_generation", sid)
    if not finals:
        return {"id": sid, "final": None, "dropped_stale": dropped, "publishable": False,
                "verdict": "no_current_result"}
    final = finals[0]
    required = final.get("required_laws") or []
    laws = final.get("laws") or {}
    publishable = (final.get("status") == "pass" and final.get("check_scope") == "complete"
                   and bool(required) and all(laws.get(l) == "pass" for l in required))
    fresh = seq.get("fresh_process")
    keys = ("status", "output_sha256", "diagnostics_sha256")
    if fresh is None:
        verdict = "fresh_process_missing"
    elif any(not final.get(k) or fresh.get(k) != final.get(k) for k in keys):
        verdict = "fresh_process_mismatch"
    else:
        verdict = "consistent"
    return {"id": sid, "final": {k: final.get(k) for k in keys + ("check_scope",)},
            "final_generation": latest, "dropped_stale": dropped,
            "publishable": publishable and verdict == "consistent", "verdict": verdict}


_STAGES = (("start", "first_useful_diagnostic"),) + tuple(zip(MILESTONES, MILESTONES[1:]))


def summarize(doc: dict, input_sha256: str | None = None) -> dict:
    require(isinstance(doc, dict) and doc.get("schema") == "semaprax.rattle-latency-samples.v1",
            "wrong_latency_schema")
    label = evidence_label(doc.get("evidence_class"))
    host = doc.get("host_id")
    require(isinstance(host, str) and host, "host_unrecorded")
    seen, cells = set(), []
    for c in doc.get("cells") or []:
        key = tuple(c.get(k) for k in ("route", "project", "edit", "warmth"))
        require(key[0] in ROUTES and key[1] in PROJECTS and key[2] in EDITS and key[3] in WARMTH,
                "unknown_cell_dimension", repr(key))
        require(key not in seen, "duplicate_cell", repr(key))
        seen.add(key)
        name = dict(zip(("route", "project", "edit", "warmth"), key))
        if c.get("status") == "unsupported":
            require(isinstance(c.get("reason"), str) and c["reason"] and not c.get("samples"),
                    "unsupported_cell_without_reason_or_with_samples", repr(key))
            cells.append(dict(name, status="unsupported", reason=c["reason"]))
            continue
        require(c.get("status") == "measured", "unknown_cell_status", repr(key))
        samples = c.get("samples") or []
        require(samples, "measured_cell_without_samples", repr(key))
        for s in samples:
            require(isinstance(s.get("milestones_us"), dict), "sample_without_milestones", repr(key))
            require(set(s["milestones_us"]) <= set(COMPONENTS), "unknown_milestone", repr(key))
        comps = {m: _component_stats([(s.get("milestones_us") or {}).get(m) for s in samples], key[3])
                 for m in COMPONENTS if any(m in (s.get("milestones_us") or {}) for s in samples)}
        stages = {}
        for a, b in _STAGES:
            gaps = [s["milestones_us"][b] - (0 if a == "start" else s["milestones_us"][a])
                    for s in samples
                    if s["milestones_us"].get(b) is not None
                    and (a == "start" or s["milestones_us"].get(a) is not None)]
            if gaps:
                stages[f"{a}->{b}"] = {"n": len(gaps), "median_us": statistics.median(gaps)}
        rss = [s.get("peak_rss_kib") for s in samples]
        cells.append(dict(name, status="measured", samples=len(samples),
                          timeouts=sum(bool(s.get("timed_out")) for s in samples),
                          components=comps, stages=stages,
                          peak_rss_kib_max=max(rss) if rss and None not in rss else "unknown",
                          solver_starts=c.get("solver_starts", "unknown"),
                          cache_outcomes=c.get("cache_outcomes", "unknown")))
    ranked = sorted(((st["median_us"], cell["route"], cell["project"], cell["edit"], name)
                     for cell in cells if cell["status"] == "measured" and cell["warmth"] == "warm"
                     and all(v.get("status") == "ok" for v in cell["components"].values())
                     for name, st in cell["stages"].items()), reverse=True)
    bottleneck = None
    if ranked:
        med, route, project, edit, stage = ranked[0]
        bottleneck = {"host_id": host, "route": route, "project": project, "edit": edit,
                      "stage": stage, "median_us": med,
                      "scope": "single host; stage medians compared only within this document"}
    sequences = [resolve_sequence(s) for s in doc.get("sequences") or []]
    return {
        "schema": "semaprax.rattle-latency-report.v1",
        "evidence_class": doc["evidence_class"], "evidence_label": label,
        "host_id": host, "inputs": {"samples_sha256": input_sha256},
        "environment": doc.get("environment", "unknown"),
        "cells": cells, "bottleneck": bottleneck, "sequences": sequences,
        "all_sequences_consistent": all(s["verdict"] == "consistent" for s in sequences),
    }
