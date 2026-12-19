#!/usr/bin/env python3
"""Read-only contract review CLI: `delta`, `laws`, and byte-exact `verify`.

Inputs are bound by exact bytes. A `.spx` source is read once, copied into a
private temporary directory and compiled there with `<semaprax> graph`, so the
graph always belongs to the hashed bytes. Nothing in the source is executed.
Reports carry no authority: `verify` recomputes from explicitly supplied
inputs and compares every byte; it never trusts facts inside the report.
"""

import argparse
import hashlib
import json
import os
import subprocess
import sys
import tempfile

import contract_delta
import graph_ir
import law_bank
from z3_runner import Z3, file_sha256

HERE = os.path.dirname(os.path.abspath(__file__))
DELTA_SCHEMA = "semaprax.contract-review.delta.v1"
LAW_SCHEMA = "semaprax.contract-review.law-assessment.v1"
VERIFY_SCHEMA = "semaprax.contract-review.verification.v1"
ANALYZER_FILES = ("checked_eval.py", "contract_delta.py", "graph_ir.py", "law_bank.py", "review.py",
                  "smt_encode.py", "z3_runner.py")
MAX_INPUT_BYTES = 8 * 1024 * 1024


class InputError(Exception):
    pass


def sha(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def read_bytes(path):
    with open(path, "rb") as handle:
        data = handle.read(MAX_INPUT_BYTES + 1)
    if len(data) > MAX_INPUT_BYTES:
        raise InputError(f"{path} exceeds {MAX_INPUT_BYTES} bytes")
    return data


def analyzer_digest():
    h = hashlib.sha256()
    for name in ANALYZER_FILES:
        data = read_bytes(os.path.join(HERE, name))
        h.update(name.encode() + b"\0" + len(data).to_bytes(8, "little") + data)
    return "sha256:" + h.hexdigest()


def compile_graph(semaprax, source, basename):
    if not semaprax or not os.path.isabs(semaprax) or not os.path.isfile(semaprax):
        raise InputError("--semaprax must be an absolute path to an existing compiler binary")
    with tempfile.TemporaryDirectory(prefix="spx-contract-review-") as tmp:
        path = os.path.join(tmp, basename)
        with open(path, "xb") as handle:
            handle.write(source)
        try:
            done = subprocess.run([semaprax, "graph", path], capture_output=True, timeout=300,
                                  env={"LC_ALL": "C"}, cwd=tmp, check=False)
        except subprocess.TimeoutExpired as exc:
            raise InputError("semaprax graph timed out") from exc
    if done.returncode != 0:
        raise InputError("semaprax graph failed: " + done.stderr.decode("utf-8", "replace")[:2000])
    return done.stdout


def load_side(source=None, graph=None, semaprax=None):
    """Return (binding, graph dict). Exactly one of source/graph is given."""
    if (source is None) == (graph is None):
        raise InputError("give exactly one of a source or a graph per side")
    if source is not None:
        data = read_bytes(source)
        graph_bytes = compile_graph(semaprax, data, os.path.basename(source))
        binding = {"binding": "source_compiled", "label": os.path.basename(source),
                   "source_sha256": sha(data), "graph_sha256": sha(graph_bytes)}
    else:
        graph_bytes = read_bytes(graph)
        binding = {"binding": "graph_only", "label": os.path.basename(graph), "graph_sha256": sha(graph_bytes)}
    doc = graph_ir.load_graph_bytes(graph_bytes)
    binding["graph_schema"] = doc.get("schema")
    binding["graph_revision"] = doc.get("revision")
    return binding, doc


def tool_profile(args):
    profile = {"analyzer": "semaprax.contract-review.v1", "analyzer_sha256": analyzer_digest()}
    profile["semaprax_sha256"] = file_sha256(args.semaprax) if getattr(args, "semaprax", None) else None
    profile["z3"] = args.solver.identity() if args.solver else None
    return profile


def canonical(doc):
    return (json.dumps(doc, sort_keys=True, separators=(",", ":"), ensure_ascii=True) + "\n").encode()


def seal(doc):
    doc["report_sha256"] = contract_delta.digest("semaprax.contract-review.report.v1", canonical(doc))
    return canonical(doc)


def _function(doc, fid):
    try:
        return graph_ir.load_function(doc, fid), None
    except graph_ir.Unsupported as exc:
        return None, {"reason": exc.reason, "at": exc.at}


def build_delta(args):
    old_binding, old_doc = load_side(args.old_source, args.old_graph, args.semaprax)
    new_binding, new_doc = load_side(args.new_source, args.new_graph, args.semaprax)
    doc = {"schema": DELTA_SCHEMA, "authority": "none", "approval": "not_granted",
           "bindings": {"old": old_binding, "new": new_binding, "function": args.function},
           "policy": {"timeout_ms": args.timeout_ms, "finite_bound": args.finite_bound,
                      "reveal_values": args.reveal_values},
           "tool_profile": tool_profile(args)}
    old, old_err = _function(old_doc, args.function)
    new, new_err = _function(new_doc, args.function)
    if old_err or new_err:
        doc["analysis"] = {"status": "unsupported", "old": old_err, "new": new_err}
    else:
        doc["analysis"] = contract_delta.analyze(old, new, args.solver, (old_binding["label"], new_binding["label"]),
                                                 args.reveal_values, args.finite_bound)
    return seal(doc)


def build_laws(args):
    binding, graph = load_side(args.source, args.graph, args.semaprax)
    req_bytes = read_bytes(args.requirement)
    try:
        req = json.loads(req_bytes.decode("utf-8"))
    except (UnicodeDecodeError, ValueError) as exc:
        raise InputError("requirement is not JSON") from exc
    if not isinstance(req, dict):
        raise InputError("requirement is not an object")
    doc = {"schema": LAW_SCHEMA, "authority": "none", "approval": "not_granted",
           "bindings": {"implementation": binding, "requirement_sha256": sha(req_bytes),
                        "requirement_label": os.path.basename(args.requirement)},
           "policy": {"timeout_ms": args.timeout_ms, "reveal_values": args.reveal_values,
                      "enumeration_cap": law_bank.ENUM_CAP, "max_mutants": law_bank.MAX_MUTANTS},
           "tool_profile": tool_profile(args)}
    fn, err = _function(graph, req.get("function"))
    if err:
        doc["assessment"] = {"status": "unsupported", **err}
    else:
        try:
            doc["assessment"] = law_bank.assess(fn, req, args.solver, args.reveal_values)
        except law_bank.RequirementError as exc:
            raise InputError(f"requirement: {exc}") from exc
    return seal(doc)


def verify(report_path, rebuild, current_bindings):
    """Source drift is checked before recomputation; then bytes must match exactly."""
    def result(status, detail=""):
        return {"schema": VERIFY_SCHEMA, "status": status, "detail": detail}
    try:
        submitted = read_bytes(report_path)
        recorded = json.loads(submitted.decode("utf-8"))
    except (OSError, UnicodeDecodeError, ValueError, InputError):
        return result("malformed_report")
    if not isinstance(recorded, dict) or recorded.get("schema") not in (DELTA_SCHEMA, LAW_SCHEMA):
        return result("malformed_report", "schema")
    try:
        for key, current in current_bindings().items():
            bound = recorded.get("bindings", {})
            for part in key.split("."):
                bound = bound.get(part, {}) if isinstance(bound, dict) else {}
            if bound != current:
                return result("source_drift", key)
        fresh = rebuild()
    except (InputError, graph_ir.Malformed, graph_ir.Unsupported, OSError) as exc:
        return result("replay_failed", str(exc)[:500])
    if fresh != submitted:
        return result("report_mismatch")
    return result("verified", recorded["report_sha256"])


def _drift_view(args):
    out = {}
    for side in ("old", "new"):
        source, graph = getattr(args, f"{side}_source", None), getattr(args, f"{side}_graph", None)
        if source:
            out[f"{side}.source_sha256"] = sha(read_bytes(source))
        elif graph:
            out[f"{side}.graph_sha256"] = sha(read_bytes(graph))
    if getattr(args, "requirement", None):
        out["requirement_sha256"] = sha(read_bytes(args.requirement))
        if args.source:
            out["implementation.source_sha256"] = sha(read_bytes(args.source))
        else:
            out["implementation.graph_sha256"] = sha(read_bytes(args.graph))
    return out


def parser():
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="command", required=True)
    for name in ("delta", "laws"):
        for mode in ("", "verify-"):
            q = sub.add_parser(mode + name)
            q.add_argument("--semaprax")
            q.add_argument("--z3", help="absolute path to z3; omitted means not provisioned")
            q.add_argument("--timeout-ms", type=int, default=10_000)
            q.add_argument("--reveal-values", action="store_true")
            q.add_argument("--output")
            if name == "delta":
                q.add_argument("--function", required=True)
                for side in ("old", "new"):
                    q.add_argument(f"--{side}-source")
                    q.add_argument(f"--{side}-graph")
                q.add_argument("--finite-bound", type=int)
            else:
                q.add_argument("--requirement", required=True)
                q.add_argument("--source")
                q.add_argument("--graph")
            if mode:
                q.add_argument("--report", required=True)
    return p


def main(argv=None, runner=None):
    args = parser().parse_args(argv)
    try:
        args.solver = Z3(args.z3, args.timeout_ms, runner=runner) if args.z3 else None
    except ValueError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    build = build_delta if args.command.endswith("delta") else build_laws
    if args.command.startswith("verify-"):
        outcome = verify(args.report, lambda: build(args), lambda: _drift_view(args))
        data = canonical(outcome)
        code = 0 if outcome["status"] == "verified" else 3 if outcome["status"] == "source_drift" else 4
    else:
        try:
            data = build(args)
        except (InputError, graph_ir.Malformed, OSError) as exc:
            print(f"error: {exc}", file=sys.stderr)
            return 2
        code = 0
    if args.output:
        with open(args.output, "xb") as handle:
            handle.write(data)
    else:
        sys.stdout.buffer.write(data)
    return code


if __name__ == "__main__":
    sys.exit(main())
