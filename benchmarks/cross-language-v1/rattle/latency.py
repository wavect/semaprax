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
import math
import os
import re
import selectors
import signal
import statistics
import subprocess
import sys
import time

from .common import EvidenceError, evidence_label, is_hex64, require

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
    require(type(timeout_s) in (int, float) and 0 < timeout_s and math.isfinite(timeout_s), "timeout_required")
    require(stdin is None or isinstance(stdin, bytes), "stdin_not_bytes")
    require(isinstance(milestones, dict) and set(milestones) <= set(MILESTONES), "unknown_milestone")
    require(hasattr(os, "wait4"), "wait4_unavailable", "peak memory needs os.wait4")
    try:
        patterns = {k: re.compile(v.encode() if isinstance(v, str) else v) for k, v in milestones.items()}
    except (TypeError, ValueError, re.error, OverflowError) as exc:
        raise EvidenceError("invalid_milestone_pattern", str(exc)) from None
    hits = dict.fromkeys(patterns)
    digests = {key: hashlib.sha256() for key in ("stdout", "stderr")}
    sizes = dict.fromkeys(digests, 0)
    partial = {key: bytearray() for key in digests}

    def observe(name, block):
        digests[name].update(block)
        sizes[name] += len(block)
        line = partial[name]
        offset = 0
        while patterns and (offset < len(block) or (not block and line)):
            end = block.find(b"\n", offset) + 1
            line.extend(block[offset:end or None])
            require(len(line) <= 4 << 20, "milestone_line_too_long", name)
            if block and not end:
                return
            now = time.monotonic_ns()
            for key, pattern in list(patterns.items()):
                if pattern.search(line):
                    hits[key] = (now - start) // 1000
                    del patterns[key]
            line.clear()
            offset = end

    # Keep the leader unreaped until the streams close. A descendant can
    # keep a pipe open after the leader exits, so signal the entire group.
    start = time.monotonic_ns()
    deadline = start + int(timeout_s * 1_000_000_000)
    pending = memoryview(stdin or b"")
    timed_out = False
    with selectors.DefaultSelector() as selector, subprocess.Popen(
        argv, cwd=cwd, env=env, close_fds=True, start_new_session=True, bufsize=0,
        stdin=subprocess.PIPE if pending else subprocess.DEVNULL,
        stdout=subprocess.PIPE, stderr=subprocess.PIPE,
    ) as proc:
        def collect():
            nonlocal pending
            for name in ("stdout", "stderr", "stdin"):
                pipe = getattr(proc, name)
                if pipe is not None:
                    os.set_blocking(pipe.fileno(), False)
                    event = selectors.EVENT_WRITE if name == "stdin" else selectors.EVENT_READ
                    selector.register(pipe, event, name)
            while True:
                left = (deadline - time.monotonic_ns()) / 1e9
                if left <= 0:
                    return None
                if not selector.get_map():
                    pid, status, usage = os.wait4(proc.pid, os.WNOHANG)
                    if pid:
                        proc.returncode = os.waitstatus_to_exitcode(status)
                        return usage
                    time.sleep(min(left, 0.001))
                    continue
                for key, _ in selector.select(min(left, 1)):
                    try:
                        if key.data == "stdin":
                            pending = pending[os.write(key.fd, pending[:65536]):]
                            if pending:
                                continue
                        else:
                            chunk = os.read(key.fd, 65536)
                            observe(key.data, chunk)
                            if chunk:
                                continue
                    except BlockingIOError:
                        continue
                    except BrokenPipeError:
                        pass
                    selector.unregister(key.fileobj)
                    key.fileobj.close()

        try:
            usage = collect()
            timed_out = usage is None
            streams_complete = proc.stdout.closed and proc.stderr.closed
        finally:
            if proc.returncode is None:
                try:
                    os.killpg(proc.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                _, status, usage = os.wait4(proc.pid, 0)
                proc.returncode = os.waitstatus_to_exitcode(status)
        end = time.monotonic_ns()

    rss = usage.ru_maxrss // 1024 if sys.platform == "darwin" else usage.ru_maxrss
    return {
        "exit_code": None if timed_out else proc.returncode,
        "timed_out": timed_out,
        "elapsed_us": (end - start) // 1000,
        "milestones_us": hits,
        "peak_rss_kib": rss,
        "streams_complete": streams_complete,
        "stdout_sha256": digests["stdout"].hexdigest(), "stdout_bytes": sizes["stdout"],
        "stderr_sha256": digests["stderr"].hexdigest(), "stderr_bytes": sizes["stderr"],
    }


def nearest_rank(sorted_values: list, percent: int):
    """Nearest-rank percentile in exact integer arithmetic."""
    return sorted_values[max(0, (percent * len(sorted_values) + 99) // 100 - 1)]


def _component_stats(values: list, warmth: str) -> dict:
    from fractions import Fraction

    for v in values:
        require(v is None or (type(v) is int and v >= 0), "bad_sample_value", repr(v))
    known = sorted(v for v in values if v is not None)
    out = {"n": len(values), "n_unknown": len(values) - len(known)}
    if not known:
        return dict(out, status="no_observation", goal_100ms_met=f"0/{len(values)}")
    out.update(p50_us=nearest_rank(known, 50), min_us=known[0], max_us=known[-1],
               goal_100ms_met=f"{sum(v <= GOAL_US for v in known)}/{len(values)}")
    if warmth == "warm" and len(known) < MIN_WARM_SAMPLES:
        return dict(out, status="insufficient_samples")
    out["p95_us"] = nearest_rank(known, 95)
    if warmth == "warm":
        def median_exact(items):
            ordered = sorted(items)
            n = len(ordered)
            return (Fraction(ordered[(n - 1) // 2]) + Fraction(ordered[n // 2])) / 2
        median = median_exact(known)
        mad = median_exact([abs(v - median) for v in known])
        out["regression_budget_us"] = int(out["p95_us"] + Fraction(3 * 7413, 5000) * mad)
    return dict(out, status="ok")


def resolve_sequence(seq: dict) -> dict:
    """Keep a validated result for the latest edit; stale results are dropped."""
    require(isinstance(seq, dict), "bad_sequence")
    sid = seq.get("id")
    require(isinstance(sid, str) and bool(sid), "bad_sequence_id")
    events = seq.get("events")
    require(isinstance(events, list) and all(isinstance(e, dict) for e in events), "bad_events", sid)
    require(all(type(e.get("t_us")) is int and e["t_us"] >= 0 for e in events), "event_time_missing", sid)
    require([e["t_us"] for e in events] == sorted(e["t_us"] for e in events), "events_out_of_order", sid)
    submitted, current, dropped = set(), {}, []
    latest = -1
    for e in events:
        gen = e.get("generation")
        require(type(gen) is int and gen >= 0, "event_generation_missing", sid)
        if e.get("kind") == "edit":
            require(gen > latest, "edit_generation_not_increasing", sid)
            submitted.add(gen)
            latest = gen
        elif e.get("kind") == "result":
            require(gen in submitted, "result_before_edit", sid)
            require(gen not in current, "duplicate_result_for_generation", sid)
            required = e.get("required_laws")
            laws = e.get("laws")
            require(isinstance(required, list) and all(isinstance(x, str) and x for x in required)
                    and len(set(required)) == len(required), "bad_required_laws", sid)
            require(isinstance(laws, dict) and all(isinstance(k, str) and k and v in ("pass", "fail", "unknown", "timeout", "error", "skipped", "pending")
                    for k, v in laws.items()), "bad_laws", sid)
            require(isinstance(e.get("status"), str) and isinstance(e.get("check_scope"), str),
                    "bad_result_status", sid)
            current[gen] = e
        else:
            raise EvidenceError("unknown_event", f"{sid}: {e.get('kind')!r}")
    require(submitted, "sequence_without_edit", sid)
    for gen, result in current.items():
        if gen != latest:
            dropped.append({"generation": gen, "t_us": result["t_us"]})
    final = current.get(latest)
    if final is None:
        return {"id": sid, "final": None, "dropped_stale": dropped, "publishable": False,
                "verdict": "no_current_result"}
    required, laws = final["required_laws"], final["laws"]
    publishable = (final["status"] == "pass" and final["check_scope"] == "complete"
                   and bool(required) and all(laws.get(law) == "pass" for law in required))
    fresh = seq.get("fresh_process")
    keys = ("status", "output_sha256", "diagnostics_sha256")
    if fresh is None:
        verdict = "fresh_process_missing"
    elif not isinstance(fresh, dict) or any(not isinstance(final.get(k), str) or not final[k]
                                              or fresh.get(k) != final[k] for k in keys):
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
    require(isinstance(doc.get("cells", []), list), "bad_cells")
    for c in doc.get("cells") or []:
        require(isinstance(c, dict), "bad_cell")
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
        require(isinstance(samples, list), "bad_samples", repr(key))
        for s in samples:
            require(isinstance(s, dict), "bad_sample", repr(key))
            require(type(s.get("timed_out", False)) is bool and type(s.get("streams_complete", True)) is bool, "bad_sample_status", repr(key))
            require(isinstance(s.get("milestones_us"), dict), "sample_without_milestones", repr(key))
            require(set(s["milestones_us"]) <= set(COMPONENTS), "unknown_milestone", repr(key))
            rss = s.get("peak_rss_kib")
            require(rss is None or (type(rss) is int and rss >= 0), "bad_peak_rss", repr(key))
            for v in s["milestones_us"].values():
                require(v is None or (type(v) is int and v >= 0), "bad_sample_value", repr(v))
            ordered = [s["milestones_us"].get(m) for m in MILESTONES]
            known = [v for v in ordered if v is not None]
            require(known == sorted(known), "milestones_out_of_order", repr(key))
        # Retain every attempt in the denominator, even after an early hit.
        observations = [s["milestones_us"] if not s.get("timed_out", False)
                        and s.get("streams_complete", True) else {} for s in samples]
        comps = {m: _component_stats([obs.get(m) for obs in observations], key[3])
                 for m in COMPONENTS if any(m in s["milestones_us"] for s in samples)}
        stages = {}
        for a, b in _STAGES:
            gaps = [obs[b] - (0 if a == "start" else obs[a]) for obs in observations
                    if obs.get(b) is not None and (a == "start" or obs.get(a) is not None)]
            if gaps:
                stages[f"{a}->{b}"] = {"n": len(gaps), "median_us": statistics.median(gaps)}
        rss = [s.get("peak_rss_kib") for s in samples]
        cells.append(dict(name, status="measured", samples=len(samples),
                          timeouts=sum(bool(s.get("timed_out")) for s in samples),
                          incomplete_streams=sum(not s.get("streams_complete", True) for s in samples),
                          components=comps, stages=stages,
                          peak_rss_kib_max=max(rss) if rss and None not in rss else "unknown",
                          solver_starts=c.get("solver_starts", "unknown"),
                          cache_outcomes=c.get("cache_outcomes", "unknown")))
    ranked = sorted(((st["median_us"], cell["route"], cell["project"], cell["edit"], name)
                     for cell in cells if cell["status"] == "measured" and cell["warmth"] == "warm"
                     and all(v.get("status") == "ok" for v in cell["components"].values())
                     for name, st in cell["stages"].items() if st["n"] >= MIN_WARM_SAMPLES), reverse=True)
    bottleneck = None
    if ranked:
        med, route, project, edit, stage = ranked[0]
        bottleneck = {"host_id": host, "route": route, "project": project, "edit": edit,
                      "stage": stage, "median_us": med,
                      "scope": "single host; stage medians compared only within this document"}
    require(isinstance(doc.get("sequences", []), list), "bad_sequences")
    sequences = [resolve_sequence(s) for s in doc.get("sequences") or []]
    if doc["evidence_class"] == "real":
        for seq in sequences:
            if seq["final"]:
                require(all(is_hex64(seq["final"][key]) for key in ("output_sha256", "diagnostics_sha256")),
                        "bad_result_digest", seq["id"])
    require(len({s["id"] for s in sequences}) == len(sequences), "duplicate_sequence_id")
    return {
        "schema": "semaprax.rattle-latency-report.v1",
        "evidence_class": doc["evidence_class"], "evidence_label": label,
        "host_id": host, "inputs": {"samples_sha256": input_sha256},
        "environment": doc.get("environment", "unknown"),
        "cells": cells, "bottleneck": bottleneck, "sequences": sequences,
        "all_sequences_consistent": bool(sequences) and all(s["verdict"] == "consistent" for s in sequences),
    }
