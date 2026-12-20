"""Profile: public wrapper -> checked scalar forwarder -> guarded Rust import.

The route is re-derived from the compiler's Graph JSON on every call. Declared
foreign behaviour (LAW-09 ``assumptions.json``), physical binding identities and
any submitted LAW-09 report are inputs to be *bound and displayed*; none of them
is promoted to a proof, and none grants execution or publication authority.
"""
from __future__ import annotations

import pathlib

from .compiler import Compiler
from .core import (ReviewRefusal, digest_of, expect_keys, parse_json, read_held,
                   require, sha256)
from .hir import Graph

SCHEMA = "semaprax.boundary-review.foreign-path.v1"
BINDING_SCHEMA = "semaprax.boundary-review.binding.v1"
CATEGORIES = ("no_effects", "no_callbacks", "no_panics", "no_shared_state")
CLASSES = ("declared", "checked_at_runtime", "independently_proved", "unknown")
# Documented in docs/FOREIGN-LAW-FRONTIER-V1.md; not derived by this module.
DOCUMENTED_GUARD_STATUS = 40909
NONCLAIMS = (
    "not_a_foreign_body_theorem",
    "no_runtime_call_observed_by_review",
    "no_sdk_guard_execution_observed_by_review",
    "adapter_bytes_bound_not_authenticated",
    "no_execution_publication_or_signing_authority",
    "not_transferable_to_other_target_or_build",
)
_BRANCHING = {"if", "match", "while", "loop", "for", "let_else", "break", "return"}


def _scalar_signature(node: dict) -> list[dict]:
    params = node.get("params")
    require(isinstance(params, list), "unsupported_signature", node["id"])
    for param in params:
        require(param.get("type_id") == "i64" and param.get("ownership_mode") == "value",
                "unsupported_signature", f"{node['id']}: {param.get('name')}")
    require(node.get("return_type_id") == "i64", "unsupported_signature", node["id"])
    return params


def _forwarded_tail(graph: Graph, fid: str) -> dict:
    """Return the sole tail operation; refuse anything but direct forwarding."""
    node = graph.function(fid)
    require(not node.get("requires_graph") and not node.get("ensures_graph"),
            "unsupported_contract", fid)
    body = node.get("body") or {}
    tail = body.get("tail")
    require(body.get("kind") == "block" and tail is not None, "unsupported_branch", fid)
    require(not body.get("statements"), "unsupported_statement", fid)
    require(tail.get("kind") not in _BRANCHING, "unsupported_branch", f"{fid}: {tail.get('kind')}")
    require(tail.get("kind") in ("call", "native_rust_import_call"),
            "unsupported_tail", f"{fid}: {tail.get('kind')}")
    ops = graph.operations(fid)
    require(len(ops) == 1, "unsupported_extra_operation", f"{fid}: {len(ops)} operations")
    params = _scalar_signature(node)
    args = tail.get("args", [])
    require(len(args) == len(params), "parameter_order_changed", f"{fid}: arity")
    for index, (arg, param) in enumerate(zip(args, params)):
        place = arg.get("place") or {}
        require(arg.get("kind") == "place" and place.get("root") == param["id"]
                and not place.get("projections"), "parameter_order_changed",
                f"{fid}: argument {index}")
    target = tail.get("callee") if tail["kind"] == "call" else tail.get("import")
    return {"kind": tail["kind"], "target": target, "site": tail.get("id"),
            "forwarded": [p["name"] for p in params]}


def derive_route(graph: Graph, wrapper: str, forwarder: str | None, import_id: str,
                 rust_path: str) -> dict:
    cycle = graph.cycle_from(wrapper)
    require(cycle is None, "call_cycle", " -> ".join(cycle or []))
    w = graph.function(wrapper)
    require(w.get("identity_origin") == "explicit" and w.get("persistent") is True,
            "wrapper_not_stable", wrapper)
    chain = [wrapper] + ([forwarder] if forwarder else [])
    hops = []
    for position, fid in enumerate(chain):
        tail = _forwarded_tail(graph, fid)
        expected = chain[position + 1] if position + 1 < len(chain) else import_id
        expected_kind = "call" if position + 1 < len(chain) else "native_rust_import_call"
        require(tail["target"] in graph.nodes, "missing_link", f"{fid} -> {tail['target']}")
        require(tail["kind"] == expected_kind and tail["target"] == expected, "wrong_link",
                f"{fid} -> {tail['target']} (expected {expected})")
        node = graph.function(fid)
        hops.append({"function": fid, "role": "wrapper" if position == 0 else "forwarder",
                     "declared_effects": list(node.get("effects", [])),
                     "edge": {"to": expected, "site": tail["site"]},
                     "forwarded_parameters": tail["forwarded"]})
    imp = graph.imports.get(import_id)
    require(imp is not None, "missing_link", f"import {import_id}")
    require(imp.get("native_rust") is True, "not_a_rust_import", import_id)
    require(imp.get("rust_path") == rust_path, "wrong_symbol",
            f"{imp.get('rust_path')} != {rust_path}")
    require(imp.get("result", {}).get("type") == "i64", "unsupported_signature", import_id)
    params = imp.get("parameters", [])
    require(len(params) == len(hops[-1]["forwarded_parameters"]) and all(
        p.get("type_id") == "i64" and p.get("ownership_mode") == "value" for p in params),
        "unsupported_signature", import_id)
    failure = imp.get("failure", {})
    require(failure.get("kind") == "status", "unguardable_import_failure", import_id)
    for hop in hops:
        missing = sorted(set(imp.get("effects", [])) - set(hop["declared_effects"]))
        require(not missing, "effect_not_propagated", f"{hop['function']}: {missing}")
    return {
        "shortest_path": chain + [import_id],
        "hops": hops,
        "import": {"id": import_id, "rust_path": imp["rust_path"],
                   "effects": list(imp.get("effects", [])),
                   "required_authority": list(imp.get("required_authority", [])),
                   "failure_domain": failure.get("domain_id")},
        "public_signature": {"params": [p["type_id"] for p in w["params"]],
                             "result": w["return_type_id"]},
        "source_facts": [
            {"fact": "direct_forwarding_without_branches_statements_or_contracts",
             "class": "independently_proved", "scope": "source_route"},
            {"fact": "parameter_order_unchanged", "class": "independently_proved",
             "scope": "source_route"},
            {"fact": "import_effects_declared_on_every_hop", "class": "independently_proved",
             "scope": "source_route"},
            {"fact": "acyclic_from_wrapper", "class": "independently_proved",
             "scope": "source_route"},
        ],
    }


def load_assumptions(data: bytes) -> tuple[list[dict], dict]:
    doc = expect_keys(parse_json(data, "assumptions"),
                      ("law_id", "law_version", "semantics", "assumption_id")
                      + tuple(f"assumes_{c}" for c in CATEGORIES), "assumptions")
    known = {"law_id", "law_version", "semantics", "assumption_id", "return_i64_range"} | {
        f"assumes_{c}" for c in CATEGORIES}
    require(set(doc) <= known, "unknown_assumption_field", ",".join(sorted(set(doc) - known)))
    conditions = []
    for category in CATEGORIES:
        assumed = doc[f"assumes_{category}"]
        require(isinstance(assumed, bool), "assumption_not_boolean", category)
        meaning = {"category": category, "assumed_absent": assumed,
                   "semantics": doc["semantics"], "law_version": doc["law_version"]}
        conditions.append({"id": f"{doc['assumption_id']}:{category}",
                           "class": "declared" if assumed else "unknown",
                           "meaning": meaning, "meaning_digest": digest_of(meaning)})
    guard = None
    if "return_i64_range" in doc:
        lo, hi = doc["return_i64_range"]
        require(isinstance(lo, int) and isinstance(hi, int) and lo <= hi,
                "invalid_return_range")
        meaning = {"category": "return_i64_range", "range": [lo, hi],
                   "semantics": doc["semantics"], "law_version": doc["law_version"]}
        conditions.append({"id": f"{doc['assumption_id']}:return_i64_range",
                           "class": "declared", "meaning": meaning,
                           "meaning_digest": digest_of(meaning)})
        guard = {"checks_on_return": ["return_i64_range"], "range": [lo, hi],
                 "checked_by": "generated SDK guard after the physical call, before publication",
                 "failure_status": {"code": DOCUMENTED_GUARD_STATUS, "origin": "documented"},
                 "does_not_check": list(CATEGORIES)}
    return conditions, {"law_id": doc["law_id"], "law_version": doc["law_version"],
                        "guard": guard}


def _inside(base: pathlib.Path, relative: str) -> pathlib.Path:
    path = (base / relative).resolve()
    require(base.resolve() in path.parents, "binding_path_escapes", relative)
    return path


def load_binding(path: pathlib.Path) -> dict:
    doc = expect_keys(parse_json(read_held(path), "binding"),
                      ("schema", "package", "features", "lockfile", "target",
                       "rust_path", "provider_source", "adapter"), "binding")
    require(doc["schema"] == BINDING_SCHEMA, "binding_schema", str(doc["schema"]))
    features = doc["features"]
    require(isinstance(features, list) and features == sorted(set(features)),
            "features_not_canonical")
    base = path.parent
    return {
        "package": doc["package"], "features": features, "target": doc["target"],
        "rust_path": doc["rust_path"],
        "lockfile": sha256(read_held(_inside(base, doc["lockfile"]))),
        "provider_source": sha256(read_held(_inside(base, doc["provider_source"]))),
        "adapter": sha256(read_held(_inside(base, doc["adapter"]))),
    }


def compare_law09_report(conditions: list[dict], data: bytes) -> dict:
    """Display a submitted LAW-09 report projection as untrusted, never as authority."""
    doc = parse_json(data, "law09_report")
    require(isinstance(doc, dict), "expected_object", "law09_report")
    declared = sorted(c["id"] for c in conditions
                      if c["class"] == "declared" and c["meaning"]["category"] in CATEGORIES)
    mismatches = []
    if sorted(doc.get("accepted_conditions", [])) != declared:
        mismatches.append("accepted_conditions")
    if doc.get("foreign_internals_proved") is not False:
        mismatches.append("claims_foreign_internals_proved")
    if doc.get("runtime_call_observed") is not False:
        mismatches.append("claims_runtime_call_observed")
    return {"digest": sha256(data), "trust": "untrusted_projection",
            "consistent_with_derivation": not mismatches, "mismatches": mismatches}


def review(compiler: Compiler, request: dict) -> dict:
    """Derive the complete read-only view from currently held inputs."""
    expect_keys(request, ("source", "wrapper", "import", "rust_path", "assumptions",
                          "binding"), "request")
    source = pathlib.Path(request["source"])
    graph_doc, graph_bytes, held = compiler.graph(source)
    graph = Graph(graph_doc, graph_bytes)
    route = derive_route(graph, request["wrapper"], request.get("forwarder"),
                         request["import"], request["rust_path"])
    assumption_bytes = read_held(request["assumptions"])
    conditions, law = load_assumptions(assumption_bytes)
    binding = load_binding(pathlib.Path(request["binding"]))
    require(binding["rust_path"] == route["import"]["rust_path"], "wrong_symbol",
            "binding rust_path differs from the linked import")
    path = route["shortest_path"]
    reliance = [{"condition": c["id"],
                 "relied_on_by": [{"caller": fid, "via": path[i:]}
                                  for i, fid in enumerate(path[:-1])]}
                for c in conditions]
    route["reliance"] = reliance
    view = {
        "schema": SCHEMA,
        "profile": "wrapper-forwarder-guarded-rust-import.v1",
        "inputs": {
            "compiler": compiler.identity, "source": held.digest_of_file(source),
            "graph": graph.identity, "assumptions": sha256(assumption_bytes),
            **{k: binding[k] for k in ("package", "features", "target", "lockfile",
                                       "provider_source", "adapter")},
        },
        "law": {"law_id": law["law_id"], "law_version": law["law_version"]},
        "route": route,
        "conditions": conditions,
        "guard": law["guard"],
        "classes": {cls: sorted([c["id"] for c in conditions if c["class"] == cls]
                                + [f["fact"] for f in route["source_facts"] if f["class"] == cls])
                    for cls in CLASSES},
        "nonclaims": list(NONCLAIMS),
    }
    if request.get("law09_report"):
        view["law09_report"] = compare_law09_report(conditions,
                                                    read_held(request["law09_report"]))
    held.recheck()
    require(sha256(read_held(request["assumptions"])) == view["inputs"]["assumptions"],
            "source_drift", "assumptions")
    view["digest"] = digest_of(view)
    return view


def changed_sections(old: dict, new: dict) -> list[str]:
    """Name exactly which held inputs and derived sections differ."""
    keys = set(old["inputs"]) | set(new["inputs"])
    changed = {k for k in keys if old["inputs"].get(k) != new["inputs"].get(k)}
    changed |= {s for s in ("route", "conditions", "guard", "law")
                if old.get(s) != new.get(s)}
    return sorted(changed)


def verify_current(compiler: Compiler, request: dict, view: dict) -> dict:
    """Recompute from held inputs; a stale or forged view refuses with the drifted keys."""
    require(view.get("digest") == digest_of({k: v for k, v in view.items() if k != "digest"}),
            "view_digest_mismatch")
    current = review(compiler, request)
    stale = changed_sections(view, current)
    require(not stale and current["digest"] == view["digest"], "stale_review",
            ",".join(stale) or "digest")
    return current


def diff_assumptions(base: dict, candidate: dict) -> dict:
    b = {c["id"]: c for c in base["conditions"]}
    c = {c["id"]: c for c in candidate["conditions"]}
    changed = [{"id": i, "base": b[i]["meaning"], "candidate": c[i]["meaning"],
                "base_class": b[i]["class"], "candidate_class": c[i]["class"]}
               for i in sorted(set(b) & set(c))
               if b[i]["meaning_digest"] != c[i]["meaning_digest"] or b[i]["class"] != c[i]["class"]]
    return {
        "added": sorted(set(c) - set(b)),
        "removed": sorted(set(b) - set(c)),
        "changed": changed,
        "unchanged": sorted(i for i in set(b) & set(c) if i not in {x["id"] for x in changed}),
        "public_signature_changed":
            base["route"]["public_signature"] != candidate["route"]["public_signature"],
        "route_changed": base["route"]["shortest_path"] != candidate["route"]["shortest_path"],
        "guard_changed": base["guard"] != candidate["guard"],
        "requires_review": bool(set(c) ^ set(b) or changed),
    }


def evaluate_policy(view: dict, policy: dict) -> dict:
    """Decide whether a host policy may rely on this view. Grants no authority."""
    expect_keys(policy, ("kind", "target"), "policy")
    kind = policy["kind"]
    conditional = [c for c in view["conditions"] if c["class"] in ("declared", "unknown")]
    if kind in ("strict", "theorem_required"):
        # A submitted report, even one claiming proof, is never consulted here.
        require(not conditional, f"{kind}_refuses_conditional_evidence",
                ",".join(c["id"] for c in conditional))
        raise ReviewRefusal(f"{kind}_has_no_foreign_theorem")
    require(kind == "conditional", "unknown_policy_kind", str(kind))
    expect_keys(policy, ("view_digest", "accepted_conditions"), "policy")
    require(policy["view_digest"] == view["digest"], "policy_view_mismatch")
    require(policy["target"] == view["inputs"]["target"], "conditional_not_transferable",
            f"{policy['target']} != {view['inputs']['target']}")
    unknown = [c["id"] for c in conditional if c["class"] == "unknown"]
    require(not unknown, "unknown_condition_not_acceptable", ",".join(unknown))
    missing = sorted({c["id"] for c in conditional} - set(policy["accepted_conditions"]))
    require(not missing, "condition_not_accepted", ",".join(missing))
    return {"accepted": True, "status": "conditional_on_foreign_assumptions",
            "accepted_conditions": sorted(c["id"] for c in conditional),
            "foreign_internals_proved": False, "grants": []}
