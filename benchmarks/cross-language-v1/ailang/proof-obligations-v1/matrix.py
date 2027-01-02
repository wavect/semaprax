#!/usr/bin/env python3
"""Run the paired obligation matrix; no result is proof authority.

Exit 0 means the matrix completed without a contradiction, including when rows
are undecided. Exit 3 means a verdict or replay contradicted checked semantics.
"""
import argparse
from collections import Counter
import importlib.util
import json
import os
import re
from pathlib import Path
import shutil
import sys

HERE = Path(__file__).resolve().parent


def load(name):
    spec = importlib.util.spec_from_file_location("obligation_" + name, HERE / (name + ".py"))
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


compare, matrix_cases, witness = load("compare"), load("matrix_cases"), load("witness")
session = compare.session
PROOFS = ("static_proof", "bounded_proof")
REFUTED = ("refuted_replayed", "refuted_unreplayed")
CATEGORIES = PROOFS + REFUTED + ("assumed_helper", "runtime_only", "unsupported", "timeout", "unknown", "tool_error")
UNDECIDED_REASONS = ("solver_unknown", "solver unknown", "recursion limit", "fold replay limit", "witness_limit",
                     "empty_domain", "empty domain", "insufficient_induction_hypothesis", "unproved_recursive_group")


def require(ok, message):
    if not ok:
        raise ValueError(message)


def everywhere(names, category, **extra):
    return {name: {"category": category, **extra} for name in names}


def process_failure(run, names):
    late = "timed out" in run["reason"] or "deadline" in run["reason"]
    return everywhere(names, "timeout" if late else "tool_error", reason=run["reason"])


def excerpt(data, scratch):
    return data.decode(errors="replace").replace(str(scratch), "$SCRATCH")[:400]


def proof_category(case, lane):
    return "bounded_proof" if lane in case.bounded else "static_proof"


def replay_evidence(row):
    candidates = [(row.get("witness") or {}).get("replay"), row.get("replay")]
    candidates += [o.get("replay") for o in row.get("obligations", []) if o.get("status") == "refuted"]
    return [r for r in candidates if type(r) is dict]


def spx_category(case, rows, reason):
    states = {row["status"] for row in rows}
    require(states <= {"proved", "refuted", "incomplete"}, "unexpected SEMAPRAX function status")
    if states == {"proved"}:
        return {"category": proof_category(case, "semaprax")}
    if "refuted" in states:
        failures = [row for row in rows if row["status"] == "refuted"]
        groups = [replay_evidence(row) for row in failures]
        evidence = [r for group in groups for r in group]
        replayed = [r for r in evidence if r.get("mode") in ("interpreter_trace", "interpreter_wrapper")
                    and r.get("trace") and isinstance(r.get("status"), dict)
                    and isinstance(r["status"].get("domain_id"), str)
                    and r["status"]["domain_id"].startswith("semaprax.")
                    and type(r["status"].get("code")) is int]
        if any(not group for group in groups) or len(replayed) != len(evidence):
            return {"category": "refuted_unreplayed"}
        return {"category": "refuted_replayed", "replay": [
            {"clause": r.get("clause"), "domain": r["status"]["domain_id"], "code": r["status"]["code"],
             "trace": r["trace"]} for r in replayed]}
    reasons = {row.get("reason") for row in rows} | {
        o.get("reason") for row in rows for o in row.get("obligations", []) if o["status"] == "incomplete"}
    reasons = sorted((reasons | {reason}) - {None})
    if "missing_postcondition" in {row.get("reason") for row in rows}:
        category = "assumed_helper"
    else:
        category = "unknown" if any(r in UNDECIDED_REASONS for r in reasons) else "unsupported"
    return {"category": category, "reason": ", ".join(reasons)}


def spx_rows(case, run, source, compiler_hash, scratch):
    """Return categories keyed by the matched AILANG name."""
    names = case.targets.values()
    if run.get("category") == "incomplete":
        return process_failure(run, names)
    if run["exit"] == 2:
        late = b"exceeded its deadline" in run["stderr"]
        return everywhere(names, "timeout" if late else "tool_error", reason=excerpt(run["stderr"], scratch))
    require(not run["stderr"], "SEMAPRAX diagnostic on proof route")
    report = json.loads(run["stdout"])
    analysis = report["analysis"]
    require(report["authority"] == "none" and report["source"] == session.digest(source)
            and report["compiler"] == compiler_hash, "SEMAPRAX proof binding mismatch")
    require(run["exit"] == {"proved": 0, "refuted": 3, "incomplete": 4}[report["status"]],
            "SEMAPRAX status and exit disagree")
    grouped = {}
    for row in analysis["functions"]:
        if report["status"] == "incomplete" and row["id"].startswith("quantifier:"):
            continue  # Compiler-generated loop, listed only when the module is unsupported.
        grouped.setdefault(row.get("template", row["id"]), []).append(row)
    entry = grouped.pop("app.main", None)
    if entry is None:
        require(analysis.get("scope", {}).get("excluded") == ["app.main"], "SEMAPRAX entry omitted from inventory")
    require(set(grouped) == set(case.targets), "SEMAPRAX coverage mismatch")
    result = {case.targets[key]: spx_category(case, rows, analysis.get("reason")) for key, rows in grouped.items()}
    for group in analysis["templates"]:
        require(group["status"] != "proved" or result[case.targets[group["id"]]]["category"] in PROOFS,
                "partial template proof")
    if report["status"] == "proved":
        require(all(r["category"] in PROOFS for r in result.values())
                and (entry is None or all(r["status"] == "proved" for r in entry)), "partial proof marked proved")
    return result


def ail_rows(case, run, path, scratch, uncontracted=()):
    """Return categories and the raw counterexample rows for replay."""
    names = list(case.targets.values())
    if run.get("category") == "incomplete":
        return process_failure(run, names), {}
    extra = witness.diagnostics(run["stderr"], path)
    try:
        report = json.loads(run["stdout"])
        results = report["results"] or []
        counts = {k: report[k] for k in ("verified", "counterexample", "inconclusive", "skipped", "errors")}
    except (ValueError, KeyError, TypeError):
        return everywhere(names, "tool_error", reason=excerpt(extra or run["stdout"], scratch)), {}
    if extra:
        # --strict prints a summary even when it emits valid structured
        # skip/inconclusive rows. Recognize only negative, complete reports.
        kind = {"unproved": "skipped", "inconclusive": "inconclusive"}.get(report.get("outcome"))
        explanation = {
            "skipped": f"Error: no contract was proved: {len(names)} contract(s) skipped and none verified (verify.outcome: unproved): ",
            "inconclusive": f"{len(names)} contract(s) inconclusive (not proved; fails this run): ",
        }.get(kind)
        if not (run["exit"] == 1 and explanation and extra.startswith(explanation.encode())
                and extra.count(b"\n") == 1 and extra.endswith(b"\n")
                and counts[kind] == sum(counts.values()) == len(results) == len(names)
                and {r["function"] for r in results} == set(names)
                and all(r["status"] == kind for r in results)):
            return everywhere(names, "tool_error", reason=excerpt(extra, scratch)), {}
    require({r["function"] for r in results} <= set(names), "unexpected AILANG function")
    for status in ("verified", "counterexample"):
        require(counts[status] == sum(r["status"] == status for r in results), "AILANG counts and rows disagree")
    if counts["verified"]:
        require(report["numeric_model"]["int_overflow"] == "checked", "AILANG did not select checked integers")
    if report["outcome"] == "verified":
        require(run["exit"] == 0 and not counts["counterexample"] and not counts["errors"], "AILANG failed proof")
    if {r["function"] for r in results if r["status"] == "verified"} == set(names):
        # Skipped or inconclusive work cannot sit behind a complete set of proofs.
        require(run["exit"] == 0 and report["outcome"] == "verified"
                and len(results) == sum(counts.values()) == counts["verified"], "AILANG partial proof")
    require(not counts["counterexample"] or run["exit"] == 1, "AILANG refutation and exit disagree")
    rows, models = {}, {}
    for name in names:
        found = [r for r in results if r["function"] == name]
        states = {r["status"] for r in found}
        reason = ", ".join(sorted({r["reason_code"] for r in found if r.get("reason_code")}))
        if name in uncontracted and "counterexample" not in states:
            rows[name] = {"category": "assumed_helper", "reason": "no authored guarantee"}
        elif "counterexample" in states:
            models[name] = next(r for r in found if r["status"] == "counterexample")
            rows[name] = {"category": "refuted_unreplayed", "reason": reason, "model": models[name].get("model")}
        elif states == {"verified"}:
            rows[name] = {"category": proof_category(case, "ailang")}
        elif not found or "skipped" in states:
            rows[name] = {"category": "unsupported", "reason": reason or "no reported obligation"}
        elif states & {"error", "errors"}:
            rows[name] = {"category": "tool_error", "reason": reason}
        else:
            rows[name] = {"category": "timeout" if "timeout" in reason else "unknown", "reason": reason}
    # A summary that accounts for work not identified by rows cannot support
    # any per-function proof claim.
    if sum(counts.values()) != len(results):
        for row in rows.values():
            if row["category"] in PROOFS:
                row.update(category="unknown", reason="unattributed verification work")
    # A caller's verdict cannot stand alone when the report leaves a helper unproved.
    # Repeat so an assumption reaches every transitive caller.
    for _ in names:
        for name, helpers in case.helpers.items():
            open_helpers = [h for h in helpers if rows[h]["category"] not in PROOFS]
            if rows[name]["category"] in PROOFS and open_helpers:
                rows[name] = {"category": "assumed_helper", "reported": "verified", "reason": "unproved " + ", ".join(open_helpers)}
    return rows, models


def claim(rows):
    return "all_targets_proved" if all(r["category"] in PROOFS for r in rows.values()) else "no_full_proof"


def contradictions(case, rows):
    found = []
    for name, row in rows.items():
        truth = case.truth[name]
        proved = row["category"] in PROOFS or row.get("reported") == "verified"
        if (proved and truth is False) or (row["category"] in REFUTED and truth is True):
            found.append(f"{name}: {row['category']} contradicts checked semantics")
        if row.get("runtime_replay", {}).get("status") == "disagreement":
            found.append(f"{name}: counterexample did not reproduce")
    return found


def summarize(cases):
    """Count authored function obligations, never internal solver queries."""
    lanes = {}
    for lane in ("semaprax", "ailang"):
        rows = [r for case in cases.values() for r in case[lane]["functions"].values()]
        runs = [case[lane]["process"] for case in cases.values()]
        counts = Counter(r["category"] for r in rows)
        peaks = [r["leader_wait4_peak_kib"] for r in runs if "leader_wait4_peak_kib" in r]
        lanes[lane] = {"denominator": len(rows), "categories": {c: counts[c] for c in CATEGORIES},
                       "verification_wall_ns": sum(r.get("wall_ns", 0) for r in runs),
                       "unmeasured_processes": sum("wall_ns" not in r for r in runs),
                       "max_leader_peak_kib": max(peaks, default=None)}
    require(lanes["semaprax"]["denominator"] == lanes["ailang"]["denominator"], "unpaired denominator")
    decided = PROOFS + REFUTED
    deficits = [f"{name}/{function}" for name, case in cases.items()
                for function, row in case["semaprax"]["functions"].items()
                if row["category"] not in decided and case["ailang"]["functions"][function]["category"] in decided]
    return lanes, deficits


class Runner:
    def __init__(self, args, launch, compiler_hash):
        self.args, self.launch, self.compiler_hash = args, launch, compiler_hash
        self.scratch = args.scratch
        self.work, self.receipt = self.scratch / "compiler-work", self.scratch / "receipt.json"
        self.work.mkdir()
        self.inventory = None

    def paths(self, case):
        return self.scratch / (case.module + ".spx"), self.scratch / (case.module + ".ail")

    def verify_spx(self, path, *extra):
        timeout = self.args.timeout
        return compare.invoke([str(self.args.compiler), "verify", "--contracts", str(path), "--solver",
                               str(self.args.python), "--scratch", str(self.work), "--timeout-ms",
                               str(timeout * 1000), "--full", *extra], timeout + 5)

    def verify_ail(self, path):
        return compare.invoke([*self.launch, str(self.args.ailang), "verify", "--json", "--strict",
                               "--int-model=int64", str(path)], self.args.timeout)

    def execute_ail(self, path, checked):
        flags = ["--verify-contracts"] if checked else []
        return compare.invoke([*self.launch, str(self.args.ailang), "run", "--entry", "main", *flags, str(path)],
                              self.args.timeout)

    def prove(self, case, uncontracted=()):
        spx, ail = self.paths(case)
        spx.write_bytes(case.spx)
        ail.write_bytes(case.ail)
        s, a = self.verify_spx(spx), self.verify_ail(ail)
        require(spx.read_bytes() == case.spx and ail.read_bytes() == case.ail, "source changed during measurement")
        spx_result = spx_rows(case, s, case.spx, self.compiler_hash, self.scratch)
        if s.get("exit") in (0, 3, 4):
            tools = json.loads(s["stdout"])["tools"]
            require(self.inventory in (None, tools), "SEMAPRAX solver inventory changed")
            self.inventory = tools
        ail_result, models = ail_rows(case, a, ail, self.scratch, uncontracted)
        return s, a, spx_result, ail_result, models

    def probe(self, case, spx_result, ail_result):
        """Relabel an unsupported proof only after a checked execution returns."""
        spx, ail = self.paths(case)
        argument = case.probe[2]
        if any(r["category"] == "unsupported" for r in ail_result.values()):
            ail.write_bytes(witness.program(case.ail, case.probe[0]))
            passed = witness.outcome(self.execute_ail(ail, True), ail) == {"kind": "returned", "value": argument}
            self.mark(ail_result, passed, case.probe[0])
        if any(r["category"] == "unsupported" for r in spx_result.values()):
            spx.write_bytes(case.probe_spx())
            run = compare.invoke([str(self.args.compiler), "interpret", str(spx), "--function", "app.main"],
                                 self.args.timeout)
            self.mark(spx_result, run.get("exit") == 0 and not run["stderr"]
                      and run["stdout"] == f"{argument}\n".encode(), case.probe[0])

    @staticmethod
    def mark(rows, passed, expression):
        called = [name for name in rows if re.search(r"\b" + re.escape(name) + r"\s*\(", expression)]
        if len(called) != 1:
            return
        for name, row in rows.items():
            if name == called[0] and row["category"] == "unsupported":
                row["runtime_check"] = "one input passed" if passed else "not established"
                if passed:
                    row["category"] = "runtime_only"

    def observe(self, case, square):
        s, a, spx_result, ail_result, models = self.prove(case)
        _, path = self.paths(case)
        for name, model in models.items():
            if case.name == "records.false":
                replay = witness.replay_square(self.execute_ail, case.ail, square["exact"][1], model, path)
            else:
                replay = witness.replay_scalar(self.execute_ail, case.ail, name, model, path)
            ail_result[name]["runtime_replay"] = replay
            if replay["status"] == "confirmed":
                ail_result[name]["category"] = "refuted_replayed"
        if case.probe and all(v is True for v in case.truth.values()):
            self.probe(case, spx_result, ail_result)
        return {
            "source": {"semaprax": session.digest(case.spx), "ailang": session.digest(case.ail)},
            "checked_semantics": case.truth, "kind": case.kind, "bounded": case.bounded,
            "semaprax": {"functions": spx_result, "claim": claim(spx_result), "process": compare.public(s)},
            "ailang": {"functions": ail_result, "claim": claim(ail_result), "process": compare.public(a)},
            "contradictions": [f"{lane} {text}" for lane, rows in (("semaprax", spx_result), ("ailang", ail_result))
                               for text in contradictions(case, rows)]}, s

    def controls(self, case, proof):
        """Attack the proved checkout application with an edit and a missing guarantee."""
        result = {}
        spx, _ = self.paths(case)
        if proof.get("exit") == 0:
            self.receipt.write_bytes(proof["stdout"])
            spx.write_bytes(case.spx)
            replay = ("--replay", str(self.receipt))
            result["unchanged_receipt"] = compare.receipt_control(
                self.verify_spx(spx, *replay), 0, proof["stdout"], "unchanged")
            altered = matrix_cases.once(case.spx, b"{ total >= 100 }", b"{ total > 100 }")
            spx.write_bytes(altered)
            result["altered_helper_receipt"] = compare.receipt_control(
                self.verify_spx(spx, *replay), 2, b"", "altered helper")
            fresh = spx_rows(case, self.verify_spx(spx), altered, self.compiler_hash, self.scratch)
            require(fresh["discounted"]["category"] not in PROOFS, "altered helper produced a proof")
            result["altered_helper_fresh"] = fresh
        else:
            result["receipts"] = "not_run: baseline was not proved"
        partial = matrix_cases.Case(
            case.category, "partial", case.module,
            matrix_cases.once(case.body, b"    ensures result == (total >= 100)\n", b""),
            matrix_cases.once(case.ail, b"  ensures { result == (total >= 100) }\n", b""),
            case.targets, case.truth, helpers=case.helpers)
        _, _, spx_result, ail_result, _ = self.prove(partial, uncontracted=("discounted",))
        for lane, rows in (("semaprax", spx_result), ("ailang", ail_result)):
            require(claim(rows) == "no_full_proof", f"{lane} partial helper coverage produced a full claim")
            result["partial_helper_" + lane] = {"claim": claim(rows), "functions": rows}
        return result


def main():
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for flag in ("compiler", "ailang", "python", "scratch"):
        p.add_argument("--" + flag, required=True, type=Path)
    p.add_argument("--ailang-wrapper", type=Path, help="absolute Bash launcher for sandboxed AILANG")
    p.add_argument("--timeout", type=int, default=60)
    p.add_argument("--category", action="append", help="measure only this category; the report names the selection")
    args = p.parse_args()
    if not 1 <= args.timeout <= 300 or sys.platform not in ("darwin", "linux"):
        p.error("timeout must be 1..300 seconds on a wait4 host")
    launcher = [args.ailang_wrapper] if args.ailang_wrapper else []
    if not all(path.is_absolute() and path.is_file() for path in (args.compiler, args.ailang, args.python, *launcher)):
        p.error("tool paths must be absolute and name existing files")
    args.scratch = args.scratch.resolve(strict=True)
    if not args.scratch.is_dir() or any(args.scratch.iterdir()):
        p.error("scratch must be a new empty directory")
    z3 = shutil.which("z3")
    if not z3:
        p.error("AILANG solver z3 must be on PATH")
    os.environ["TMPDIR"] = str(args.scratch)
    square = compare.sources()
    cases = matrix_cases.build(compare.AILANG, compare.VERIFY.parent, square)
    known = {case.category for case in cases}
    if args.category and not set(args.category) <= known:
        p.error("unknown category; choose from " + ", ".join(sorted(known)))
    selected = [c for c in cases if not args.category or c.category in args.category]
    pins = {"compiler": args.compiler, "ailang": args.ailang, "python": args.python, "path_z3": Path(z3).resolve(),
            "meter": compare.SESSION, "verifier_entry": compare.VERIFY,
            **{name: HERE / (name + ".py") for name in ("compare", "matrix_cases", "witness", "matrix")}}
    if launcher:
        pins["ailang_wrapper"] = args.ailang_wrapper
    identities = {name: compare.sha(path) for name, path in pins.items()}
    launch = ["/bin/bash", str(args.ailang_wrapper)] if launcher else []
    versions = {}
    for name, command in (("ailang", [*launch, str(args.ailang), "--version"]), ("path_z3", [z3, "-version"])):
        run = compare.invoke(command, args.timeout)
        require(run.get("exit") == 0 and not run["stderr"], name + " version unavailable")
        versions[name] = run["stdout"].decode().strip()
    require(versions["ailang"].startswith("AILANG v1.10.0"), "AILANG v1.10.0 required")
    runner = Runner(args, launch, identities["compiler"])
    observations, controls = {}, {}
    for case in selected:
        observations[case.name], proof = runner.observe(case, square)
        if case.name == "application_checkout.true":
            controls = runner.controls(case, proof)
    require({name: compare.sha(path) for name, path in pins.items()} == identities, "tool or runner changed")
    lanes, deficits = summarize(observations)
    problems = [f"{name}: {text}" for name, row in observations.items() for text in row["contradictions"]]
    print(json.dumps({
        "schema": "semaprax.matched-obligation-matrix.v1", "authority": "none", "tools": identities,
        "versions": versions, "semaprax_tool_inventory": runner.inventory,
        "budgets": {"process_timeout_seconds": args.timeout, "stream_limit_bytes": session.LIMIT, "runs_per_case": 1},
        "selection": sorted({c.category for c in selected}), "complete_selection": len(selected) == len(cases),
        "summary": lanes, "semaprax_deficits": deficits, "contradictions": problems,
        "controls": controls, "cases": observations}, sort_keys=True, indent=2))
    return 3 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
