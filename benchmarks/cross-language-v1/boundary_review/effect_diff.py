"""Per-entrypoint effect, failure, publication and target comparison.

For an exact base and candidate, every fact is recomputed from compiler Graph
JSON and real compiler build admission. Execution facts appear only when an
explicitly produced receipt (``observe``) matches the current held source and
compiler; otherwise they stay ``unobserved``. Viewing grants nothing.
"""
from __future__ import annotations

import math
import pathlib

from .compiler import Compiler
from .core import canonical, digest_of, expect_keys, require
from .hir import PROJECT_GRAPH_SCHEMAS, Graph, ProjectGraph
from .observe import RECEIPT_SCHEMA

SCHEMA = "semaprax.boundary-review.target-effects.v1"
SUMMARY_SCHEMA = "semaprax.boundary-review.target-effects-summary.v1"
STDOUT_OP = "core.host.stdout-write"
EFFECT_OPS = ("host", "foreign", "import", "unresolved")
NONCLAIMS = (
    "no_execution_by_review", "no_capability_or_permit_granted",
    "no_publication_or_contract_approval", "not_a_general_capability_flow_proof",
    "foreign_behavior_unknown_without_declared_assumptions",
)


NOT_PROJECTED = ("module_permits", "declared_effects", "reachable_operations",
                 "failure", "transcript")


def _project_facts(graph: ProjectGraph, entry: str) -> dict:
    """A Project graph supports call edges only; every other fact stays unknown."""
    return {"projection": "project_edges_only",
            "reachable_functions": graph.reachable_functions(entry),
            "not_projected": list(NOT_PROJECTED), "foreign": [], "unresolved": [],
            "transcript": None}


def _side_facts(graph: Graph, entry: str) -> dict:
    node = graph.function(entry)
    reach = graph.reachable(entry)
    ops = [op for op in reach["operations"] if op["op"] in EFFECT_OPS]
    writes_stdout = any(op["target"] == STDOUT_OP for op in ops)
    transcript = None
    if writes_stdout:
        require(graph.transcript is not None, "missing_transcript_policy", entry)
        transcript = {"publication": graph.transcript.get("publication"),
                      "failure": graph.transcript.get("failure"),
                      "max_transcript_bytes": graph.transcript.get("max_transcript_bytes")}
    return {
        "projection": "module_hir",
        "module_permits": sorted(graph.permits),
        "declared_effects": sorted(node.get("effects", [])),
        "reachable_operations": ops,
        "foreign": [{"import": op["target"], "path": op["path"], "behavior": "unknown",
                     "provider": "missing"} for op in ops if op["op"] == "foreign"],
        "unresolved": reach["unresolved"],
        "failure": graph.failure_facts(entry),
        "transcript": transcript,
    }


def _ordered_keys(sources: list[dict]) -> list[tuple]:
    return [(s["lane"], s["producer"], s["callee"]) for s in sources]


def _changes(entry: str, base: dict, cand: dict, ev: dict) -> list[dict]:
    out = []

    def add(category, change, item, path):
        out.append({"entrypoint": entry, "category": category, "change": change,
                    "item": item, "path": path, "tag": "static", "evidence": ev[change]})

    require(base["projection"] == cand["projection"], "mixed_projection", entry)
    if base["projection"] == "project_edges_only":
        b_paths = {p[-1]: p for p in base["reachable_functions"]}
        c_paths = {p[-1]: p for p in cand["reachable_functions"]}
        for fid in sorted(c_paths.keys() - b_paths.keys()):
            add("reachable_functions", "added", fid, c_paths[fid])
        for fid in sorted(b_paths.keys() - c_paths.keys()):
            add("reachable_functions", "removed", fid, b_paths[fid])
        return out

    for category, path_of in (("module_permits", lambda _: []),
                              ("declared_effects", lambda _: [entry])):
        for item in sorted(set(cand[category]) - set(base[category])):
            add(category, "added", item, path_of(item))
        for item in sorted(set(base[category]) - set(cand[category])):
            add(category, "removed", item, path_of(item))
    b_ops = {(o["op"], o["target"]): o for o in base["reachable_operations"]}
    c_ops = {(o["op"], o["target"]): o for o in cand["reachable_operations"]}
    for key in sorted(c_ops.keys() - b_ops.keys()):
        category = "unknown_foreign_behavior" if key[0] == "foreign" else "reachable_operations"
        add(category, "added", f"{key[0]}:{key[1]}", c_ops[key]["path"])
    for key in sorted(b_ops.keys() - c_ops.keys()):
        category = "unknown_foreign_behavior" if key[0] == "foreign" else "reachable_operations"
        add(category, "removed", f"{key[0]}:{key[1]}", b_ops[key]["path"])
    b_src = _ordered_keys(base["failure"]["status_sources"])
    c_src = _ordered_keys(cand["failure"]["status_sources"])
    for item in [k for k in c_src if k not in b_src]:
        add("failure_sources", "added", ":".join(str(x) for x in item), [entry])
    for item in [k for k in b_src if k not in c_src]:
        add("failure_sources", "removed", ":".join(str(x) for x in item), [entry])
    common_b = [k for k in b_src if k in c_src]
    common_c = [k for k in c_src if k in b_src]
    if common_b != common_c:
        add("failure_order", "changed", "relative order of retained status sources", [entry])
    if base["failure"]["cleanup_obligations"]["digest"] != cand["failure"]["cleanup_obligations"]["digest"]:
        add("cleanup_obligations", "changed", "cleanup slots or exit finalization order", [entry])
    if base["failure"]["publication"] != cand["failure"]["publication"]:
        add("publication_exits", "changed", "commit/return-failure exit counts", [entry])
    if base["transcript"] != cand["transcript"]:
        item = "stdout transcript may now be staged" if cand["transcript"] else \
            "stdout transcript no longer staged"
        stdout = c_ops.get(("host", STDOUT_OP)) or b_ops.get(("host", STDOUT_OP))
        add("output_publication", "added" if cand["transcript"] else "removed", item,
            stdout["path"] if stdout else [entry])
    return out


def _receipt_for(receipts: list[dict], side_source: str, compiler: Compiler, target: str,
                 mode: str) -> dict | None:
    matches = []
    for receipt in receipts:
        require(receipt.get("schema") == RECEIPT_SCHEMA, "unknown_receipt_schema")
        require(receipt.get("digest") == digest_of(
            {k: v for k, v in receipt.items() if k != "digest"}), "receipt_digest_mismatch")
        if receipt["source"] == side_source and receipt["target"] == target \
                and receipt["stdout_mode"] == mode:
            require(receipt["compiler"] == compiler.identity, "stale_receipt_compiler")
            matches.append(receipt)
    require(len(matches) <= 1, "ambiguous_receipts", f"{target}/{mode}")
    return matches[0] if matches else None


def _execution_facts(facts: dict, receipt: dict | None, broken: dict | None) -> dict:
    """Keep transcript creation, success-only sealing and physical flush distinct."""
    if facts["projection"] == "project_edges_only":
        out = {"transcript_creation": {"value": "not_projected", "tag": "unobserved"},
               "sealing_policy": {"value": "not_projected", "tag": "unobserved"}}
    else:
        staged = facts["transcript"] is not None
        out = {"transcript_creation": {"value": "may_stage" if staged else "none",
                                       "tag": "static", "evidence": "graph"},
               "sealing_policy": {"value": facts["transcript"]["publication"] if staged else None,
                                  "tag": "static", "evidence": "graph"}}
    if receipt is None:
        out["observed_outcome"] = {"tag": "unobserved"}
    else:
        out["observed_outcome"] = {
            "tag": "tested", "evidence": receipt["digest"], "exit": receipt["exit"],
            "build_refusal": receipt["build_refusal"], "stderr_code": receipt["stderr_code"],
            "stdout_hex": receipt["stdout_hex"],
            "sealed": receipt["exit"] == 0 and receipt["build_refusal"] is None,
            "discarded_on_failure": receipt["exit"] not in (0, None) and receipt["stdout_hex"] == ""}
    if broken is None:
        out["physical_flush"] = {"tag": "unobserved"}
    else:
        out["physical_flush"] = {"tag": "tested", "evidence": broken["digest"],
                                 "stdout": "closed_pipe", "exit": broken["exit"],
                                 "adapter_failure": receipt is not None and receipt["exit"] == 0 and broken["exit"] not in (0, None)}
    return out


def _side(compiler: Compiler, path: pathlib.Path, entrypoints: list[str],
          receipts: list[dict]) -> tuple[dict, dict]:
    graph_doc, data, held = compiler.graph(path)
    project = graph_doc["schema"] in PROJECT_GRAPH_SCHEMAS
    graph = ProjectGraph(graph_doc, data) if project else Graph(graph_doc, data)
    source_id = digest_of(held.digests)
    targets = {t: compiler.admission(path, t) for t in ("native", "wasm")}
    facts = {e: _project_facts(graph, e) if project else _side_facts(graph, e)
             for e in entrypoints}
    # Receipts are produced for single source files; a Project side has none.
    side_digest = next(iter(held.digests.values())) if len(held.digests) == 1 else source_id
    execution = {t: {"receipt": _receipt_for(receipts, side_digest, compiler, t, "pipe"),
                     "broken": _receipt_for(receipts, side_digest, compiler, t, "broken_pipe")}
                 for t in ("interpreter", "native")}
    held.recheck()
    binding = {"source": source_id, "held_files": held.digests, "graph": graph.identity}
    # The interpreter has no compile-only admission route: without a receipt it is
    # unevaluated, never inferred from the native or Wasm result.
    interp = execution["interpreter"]["receipt"]
    targets["interpreter"] = (
        {"status": "unevaluated", "code": None, "evidence": None} if interp is None else
        {"status": "observed", "code": interp["stderr_code"], "evidence": interp["digest"]})
    native = execution["native"]["receipt"]
    if native is not None:
        targets["native"]["observed"] = native["digest"]
        targets["native"]["observed_adapter"] = native.get("adapter")
    # The observer executes only main, never its siblings in isolation.
    observed_entries = set() if project else {fid for fid, fn in graph.functions.items() if fn["name"] == "main"}
    side = {"binding": binding, "targets": targets, "facts": facts,
            "execution": {e: {t: _execution_facts(facts[e],
                                                  execution[t]["receipt"] if e in observed_entries else None,
                                                  execution[t]["broken"] if e in observed_entries else None)
                              for t in ("interpreter", "native")} for e in entrypoints}}
    return side, graph.identity


def review_effects(compiler: Compiler, request: dict, receipts: list[dict] | None = None) -> dict:
    """Recompute the complete per-target evidence for one exact base/candidate pair."""
    expect_keys(request, ("base", "candidate", "entrypoints"), "request")
    entrypoints = list(request["entrypoints"])
    require(entrypoints and len(entrypoints) <= 64 and len(set(entrypoints)) == len(entrypoints),
            "invalid_entrypoints")
    receipts = list(receipts or [])
    base, base_graph = _side(compiler, pathlib.Path(request["base"]), entrypoints, receipts)
    cand, cand_graph = _side(compiler, pathlib.Path(request["candidate"]), entrypoints, receipts)
    ev = {"added": [cand_graph["digest"]], "removed": [base_graph["digest"]],
          "changed": [base_graph["digest"], cand_graph["digest"]]}
    entries = {}
    for entry in entrypoints:
        changes = _changes(entry, base["facts"][entry], cand["facts"][entry], ev)
        entries[entry] = {
            "changes": changes,
            "unknown": {"foreign": cand["facts"][entry]["foreign"],
                        "unresolved_edges": cand["facts"][entry]["unresolved"]},
            "base": base["facts"][entry], "candidate": cand["facts"][entry],
            "execution": {"base": base["execution"][entry],
                          "candidate": cand["execution"][entry]},
        }
    evidence = {"schema": SCHEMA, "compiler": compiler.identity,
                "base": {k: base[k] for k in ("binding", "targets")},
                "candidate": {k: cand[k] for k in ("binding", "targets")},
                "entrypoints": entries, "nonclaims": list(NONCLAIMS)}
    evidence["digest"] = digest_of(evidence)
    return evidence


def summarize(evidence: dict) -> dict:
    """A compact, complete-count view whose every line links into ``evidence``."""
    require(evidence.get("schema") == SCHEMA, "unknown_evidence_schema")
    require(evidence["digest"] == digest_of({k: v for k, v in evidence.items() if k != "digest"}),
            "evidence_digest_mismatch")
    entries = {}
    for entry, detail in evidence["entrypoints"].items():
        counts: dict[str, dict[str, int]] = {}
        links = []
        for index, change in enumerate(detail["changes"]):
            bucket = counts.setdefault(change["category"], {})
            bucket[change["change"]] = bucket.get(change["change"], 0) + 1
            links.append({"category": change["category"], "change": change["change"],
                          "item": change["item"], "path": " -> ".join(change["path"]),
                          "ref": f"#/entrypoints/{entry}/changes/{index}"})
        execution = detail["execution"]["candidate"]
        entries[entry] = {
            "total_changes": len(detail["changes"]), "counts": counts, "changes": links,
            "unknown_foreign": len(detail["unknown"]["foreign"]),
            "unresolved_edges": len(detail["unknown"]["unresolved_edges"]),
            "writes_stdout": "not_projected"
            if detail["candidate"]["projection"] == "project_edges_only"
            else detail["candidate"]["transcript"] is not None,
            "observed": {t: {"outcome": execution[t]["observed_outcome"]["tag"],
                             "flush": execution[t]["physical_flush"]["tag"]}
                         for t in ("interpreter", "native")},
        }
    targets = {side: {t: {"status": v["status"], "code": v["code"]}
                      for t, v in evidence[side]["targets"].items()}
               for side in ("base", "candidate")}
    summary = {"schema": SUMMARY_SCHEMA, "evidence": evidence["digest"],
               "base_source": evidence["base"]["binding"]["source"],
               "candidate_source": evidence["candidate"]["binding"]["source"],
               "base_graph": evidence["base"]["binding"]["graph"]["revision"],
               "candidate_graph": evidence["candidate"]["binding"]["graph"]["revision"],
               "targets": targets, "entrypoints": entries,
               "grants": [], "nonclaims": list(NONCLAIMS)}
    summary["digest"] = digest_of(summary)
    return summary


def verify_summary(summary: dict, evidence: dict) -> None:
    """The summary must be exactly what the complete evidence implies."""
    require(summarize(evidence) == summary, "summary_does_not_match_evidence")


def verify_current_effects(compiler: Compiler, request: dict, summary: dict,
                           receipts: list[dict] | None = None) -> dict:
    """Recompute from current held inputs before showing a previously produced summary."""
    current = summarize(review_effects(compiler, request, receipts))
    require(canonical(current) == canonical(summary), "stale_review",
            f"{summary.get('digest')} != {current['digest']}")
    return current


def token_cost(summary: dict, evidence: dict, separate_reports: list[bytes]) -> dict:
    """Byte and estimated-token cost of the summary versus separate retrieval."""
    s = len(canonical(summary))
    e = len(canonical(evidence))
    r = sum(len(x) for x in separate_reports)
    from repair_context.common import CheckedFailure, PINNED_TOKENIZERS, TokenCounter
    counter = TokenCounter()
    measured = {}
    for name in sorted(PINNED_TOKENIZERS):
        try:
            measured[name] = {"summary": counter.count(canonical(summary), name),
                              "complete_evidence": counter.count(canonical(evidence), name),
                              "separate_reports": sum(counter.count(x, name) for x in separate_reports)}
        except CheckedFailure as exc:
            measured[name] = {"unavailable": exc.reason}
    return {"local_tokenizers": measured,
            "summary_bytes": s, "complete_evidence_bytes": e, "separate_reports_bytes": r,
            "estimated_tokens": {"summary": math.ceil(s / 4), "separate_reports": math.ceil(r / 4)},
            "estimate_method": "ceil(bytes / 4); not a model tokenizer count"}
