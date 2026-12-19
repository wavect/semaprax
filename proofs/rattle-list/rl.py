"""rattle-list: accumulator reversal proof, proof-step automation and backend measurement.

Usage (all tool paths explicit and absolute; see README.md):
  python3 -I rl.py pins [--write]
  python3 -I rl.py fixtures [--write] [--mutants-out DIR]
  python3 -I rl.py prove --semaprax BIN --lean LEAN --mode hand|auto|compare [--supplied FILE] [--source FILE] --out DIR
  python3 -I rl.py replay --semaprax BIN --lean LEAN --certificate FILE [--module FILE] [--source FILE]
  python3 -I rl.py mutants --lean LEAN --out DIR
  python3 -I rl.py bench --semaprax BIN [--node BIN] [--clang BIN] --out DIR [--quick]
Exit status: 0 accepted, 1 refused or incomplete, 2 usage.
"""
from __future__ import annotations

import argparse
import json
import pathlib
import sys
import subprocess
import tempfile
import time

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))

import auto  # noqa: E402
import bench  # noqa: E402
import kernel  # noqa: E402
import spxlist  # noqa: E402
from spxlist import Refusal  # noqa: E402


def _write(path: pathlib.Path, obj: object) -> None:
    path.write_text(json.dumps(obj, indent=2, sort_keys=True, ensure_ascii=False) + "\n", encoding="utf-8")


def _fresh(path: str) -> pathlib.Path:
    out = pathlib.Path(path).resolve()
    if out.exists():
        raise Refusal("output_exists", f"{out}; choose a new directory")
    out.mkdir(parents=True)
    return out


def _source(path: str | None) -> str:
    return spxlist.check_fixture() if path is None else pathlib.Path(path).read_text("utf-8")


def cmd_pins(args) -> int:
    if args.write:
        spxlist.PINS.write_bytes(spxlist.canonical_json(spxlist.compute_pins()))
        print(f"wrote {spxlist.PINS}; review before keeping it")
        return 0
    spxlist.check_pins()
    print("pins match")
    return 0


def cmd_fixtures(args) -> int:
    text = spxlist.generate_fixture()
    if args.write:
        spxlist.FIXTURE.write_text(text, encoding="utf-8")
    spxlist.check_fixture()
    defs, coverage = spxlist.admitted(text)
    spxlist.check_reference_binding(defs)
    mutants = {name: spxlist.mutant_source(name, text) for name in sorted(spxlist.MUTANTS)}
    if args.mutants_out:
        out = _fresh(args.mutants_out)
        for name, source in mutants.items():
            (out / f"{name}.spx").write_text(source, encoding="utf-8")
    print(json.dumps({
        "fixture_sha256": spxlist.digest(text.encode("utf-8")),
        "definitions_sha256": spxlist.digest(spxlist.lean_definitions(defs).encode("utf-8")),
        "coverage": coverage,
        "mutants": {name: spxlist.digest(source.encode("utf-8")) for name, source in mutants.items()},
    }, indent=2, sort_keys=True))
    return 0


def _tokens(tactics: dict[str, str], names) -> int:
    return sum(spxlist.token_count(tactics[name]) for name in names)


def checked_source(source: str, compiler: str) -> dict:
    """Bind the complete source snapshot before using the small List translator."""
    binary = bench.explicit_tool(compiler, "semaprax")
    if not binary:
        raise Refusal("compiler_unavailable")
    with tempfile.TemporaryDirectory() as work:
        path = pathlib.Path(work) / "subject.spx"
        path.write_bytes(source.encode("utf-8"))
        done = subprocess.run([binary, "graph", path], env={}, cwd=work, capture_output=True, timeout=120)
        if done.returncode:
            raise Refusal("compiler_refused")
        graph = json.loads(done.stdout)
        functions = {n["id"]: n["name"] for n in graph["nodes"] if n["kind"] == "function"}
        for name in ("append", "reverse", "reverse_onto", "reverse_fast"):
            if functions.get("list." + name) != name:
                raise Refusal("wrong_checked_binding", name)
        return {"graph_revision": graph["revision"], "graph_sha256": spxlist.digest(done.stdout),
                "compiler_sha256": spxlist.digest(binary.read_bytes())}


def cmd_prove(args) -> int:
    spxlist.check_pins()
    started = time.perf_counter()
    source, theorems = _source(args.source), spxlist.load_statements()
    out, lean = _fresh(args.out), kernel.Lean(args.lean)
    checked = checked_source(source, args.semaprax)
    new = [t["name"] for t in theorems if not t["protected"]]
    lean.ensure_pinned()
    report = {"schema": "semaprax.rattle-list-proof-report.v1", "common_setup_seconds": round(time.perf_counter() - started, 3), "evidence_class": "static_kernel",
              "checked_subject": checked, "mode": args.mode, "source_sha256": spxlist.digest(source.encode("utf-8")),
              "change_tokens": spxlist.token_count(spxlist.OPTIMIZED)}
    ok = True
    if args.mode in ("hand", "compare"):
        seconds, processes, wall = lean.seconds, lean.processes, time.perf_counter()
        module = kernel.hand_module(theorems)
        certificate = kernel.prove(lean, source, theorems, module)
        _write(out / "hand-certificate.json", certificate)
        report["hand"] = {
            "accepted_goals": len(theorems), "model_requests_by_harness": 0,
            "certificate": "hand-certificate.json",
            "proof_module_sha256": certificate["proof_module_sha256"],
            "kernel_seconds": round(lean.seconds - seconds, 3),
            "kernel_processes": lean.processes - processes,
            "wall_seconds": round(time.perf_counter() - wall, 3),
            "proof_bytes": len(certificate["lean_source"].encode("utf-8")),
            "protected_tokens": _tokens(module["tactics"], spxlist.PROTECTED_NAMES),
            "authored_tokens_new_goals": _tokens(module["tactics"], new),
            "axioms": certificate["axioms"],
        }
    if args.mode in ("auto", "compare"):
        seconds, processes, wall = lean.seconds, lean.processes, time.perf_counter()
        supplied = auto.load_supplied(args.supplied) if args.supplied else {}
        result = auto.search(lean, source, theorems, supplied)
        search_seconds = round(lean.seconds - seconds, 3)
        _write(out / "search.json", result)
        entry = {"complete": result["complete"], "residual_goals": [r["goal"] for r in result["residuals"]],
                 "accepted_goals": len(result["tactics"]), "provenance": result["provenance"],
                 "search_kernel_seconds": search_seconds, **result["counters"]}
        if result["complete"]:
            module = kernel.build_module("auto", result["tactics"], result["provenance"])
            before = lean.seconds
            certificate = kernel.prove(lean, source, theorems, module)
            _write(out / "auto-certificate.json", certificate)
            entry.update(certificate="auto-certificate.json",
                         proof_module_sha256=certificate["proof_module_sha256"],
                         replay_kernel_seconds=round(lean.seconds - before, 3),
                         proof_bytes=len(certificate["lean_source"].encode("utf-8")),
                         axioms=certificate["axioms"])
        else:
            _write(out / "residuals.json", {"schema": "semaprax.rattle-list-residuals.v1",
                                            "residuals": result["residuals"]})
            entry["certificate"] = None
            ok = False
        entry.update(kernel_seconds=round(lean.seconds - seconds, 3),
                     kernel_processes=lean.processes - processes,
                     wall_seconds=round(time.perf_counter() - wall, 3))
        report["auto"] = entry
    if args.mode == "compare" and report["auto"]["certificate"]:
        hand, auto_entry = report["hand"], report["auto"]
        saves = auto_entry["supplied_tokens"] < hand["authored_tokens_new_goals"] \
            and auto_entry["kernel_seconds"] <= 3 * max(hand["kernel_seconds"], 0.001)
        report["comparison"] = {
            "rule": "automation saves only if supplied tokens < hand tokens for the new goals "
                    "and its kernel time is at most 3x the hand replay",
            "supplied_tokens": auto_entry["supplied_tokens"],
            "hand_tokens_new_goals": hand["authored_tokens_new_goals"],
            "model_requests": auto_entry["model_requests_by_harness"],
            "supplied_steps": auto_entry["supplied_steps_consumed"],
            "external_authoring_requests": None,
            "auto_kernel_seconds": auto_entry["kernel_seconds"],
            "hand_kernel_seconds": hand["kernel_seconds"],
            "local_threshold_met": saves,
            "verdict": "retain_as_experiment",
            "defaults_changed": False,
        }
    report["lean_version"] = lean.version_line
    report["wall_seconds"] = round(time.perf_counter() - started, 3)
    _write(out / "report.json", report)
    print(json.dumps(report, indent=2, sort_keys=True))
    return 0 if ok else 1


def cmd_replay(args) -> int:
    spxlist.check_pins()
    certificate = spxlist.load_json(pathlib.Path(args.certificate))
    module = spxlist.load_json(pathlib.Path(args.module)) if args.module else None
    lean = kernel.Lean(args.lean)
    source = _source(args.source)
    checked_source(source, args.semaprax)
    kernel.replay(lean, certificate, source, spxlist.load_statements(), module)
    print(json.dumps({"status": "replayed", "proof_module_sha256": certificate["proof_module_sha256"],
                      "kernel_seconds": round(lean.seconds, 3), "lean_version": lean.version_line}))
    return 0


def cmd_mutants(args) -> int:
    spxlist.check_pins()
    base, theorems = spxlist.check_fixture(), spxlist.load_statements()
    out, rows = _fresh(args.out), {}
    for name in sorted(spxlist.MUTANTS):
        source = spxlist.mutant_source(name, base)
        row: dict = {"source_sha256": spxlist.digest(source.encode("utf-8"))}
        rows[name] = row
        try:
            defs, _ = spxlist.admitted(source)
        except Refusal as refusal:
            row.update(host_profile=f"refused:{refusal.code}", rejected=True)
            continue
        row["host_profile"] = "admitted"
        lean = kernel.Lean(args.lean)
        try:
            kernel.prove(lean, source, theorems, kernel.hand_module(theorems))
            row["hand_module"] = "ACCEPTED"
        except Refusal as refusal:
            row["hand_module"] = f"refused:{refusal.code}"
        row["triage"] = auto.triage(lean, spxlist.lean_definitions(defs), [t for t in theorems if not t["protected"]])
        row["rejected"] = row["hand_module"] != "ACCEPTED"
    # A changed theorem statement cannot reuse a certificate prepared for the fixed one.
    prepared = kernel.prepare(base, theorems, kernel.hand_module(theorems))
    changed = [dict(t, rhs="input") if t["name"] == "reverse_fast_eq" else t for t in theorems]
    try:
        kernel.verify_before_kernel({**prepared, "axioms": []}, base, changed)
        rows["changed_theorem"] = {"rejected": False}
    except Refusal as refusal:
        rows["changed_theorem"] = {"rejected": True, "refusal": refusal.code, "detail": refusal.detail}
    _write(out / "mutants.json", rows)
    print(json.dumps(rows, indent=2, sort_keys=True))
    return 0 if all(row["rejected"] for row in rows.values()) else 1


def cmd_bench(args) -> int:
    out = _fresh(args.out)
    report = bench.run(args.semaprax, args.node, args.clang, out, args.quick)
    _write(out / "bench-report.json", report)
    gates = report["gates"]
    print(json.dumps(gates, indent=2, sort_keys=True))
    required = (gates["results_match_oracle"], gates["spine_bound_enforced"],
                gates["mutants_rejected_dynamically"], gates["model_counts_linear_fast_quadratic_reference"])
    return 0 if all(required) else 1


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(prog="rl.py", description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="command", required=True)
    p = sub.add_parser("pins")
    p.add_argument("--write", action="store_true")
    p = sub.add_parser("fixtures")
    p.add_argument("--write", action="store_true")
    p.add_argument("--mutants-out")
    p = sub.add_parser("prove")
    p.add_argument("--semaprax", required=True)
    p.add_argument("--lean", required=True)
    p.add_argument("--mode", choices=("hand", "auto", "compare"), required=True)
    p.add_argument("--supplied")
    p.add_argument("--source")
    p.add_argument("--out", required=True)
    p = sub.add_parser("replay")
    p.add_argument("--semaprax", required=True)
    p.add_argument("--lean", required=True)
    p.add_argument("--certificate", required=True)
    p.add_argument("--module")
    p.add_argument("--source")
    p = sub.add_parser("mutants")
    p.add_argument("--lean", required=True)
    p.add_argument("--out", required=True)
    p = sub.add_parser("bench")
    p.add_argument("--semaprax", required=True)
    p.add_argument("--node")
    p.add_argument("--clang")
    p.add_argument("--out", required=True)
    p.add_argument("--quick", action="store_true")
    args = parser.parse_args(argv)
    handler = {"pins": cmd_pins, "fixtures": cmd_fixtures, "prove": cmd_prove, "replay": cmd_replay,
               "mutants": cmd_mutants, "bench": cmd_bench}[args.command]
    try:
        return handler(args)
    except Refusal as refusal:
        print(json.dumps({"status": "refused", "code": refusal.code, "detail": refusal.detail}), file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
