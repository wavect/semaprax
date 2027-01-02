#!/usr/bin/env python3
"""Matched checked-record proof observations; no result is proof authority."""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import sys

HERE = Path(__file__).resolve().parent
AILANG = HERE.parent
ROOT = HERE.parents[3]
SESSION = AILANG / "contract_session.py"
VERIFY = ROOT / "scripts/graph_review/verify_contracts.py"

spec = importlib.util.spec_from_file_location("contract_session", SESSION)
session = importlib.util.module_from_spec(spec)
spec.loader.exec_module(session)

SPX_EXTRA = b'@id("square.unconstrained")\nfn unconstrained(d: Input) -> i64\n    ensures result >= 0\n{\n    d.count * d.count\n}\n\n'
AIL_EXTRA = b'export pure func unconstrained(d: Input) -> int\n  ensures { result >= 0 }\n{ d.count * d.count }\n'
CASES = {
    # Each source contains exactly one contracted implementation.
    "exact": (b"result == d.count * d.count", "proved", "verified"),
    "false": (b"result > 0", "refuted", "counterexample"),
    "weak": (b"result >= 0", "proved", "verified"),
}


def sha(path):
    with path.open("rb") as stream:
        return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()


def once(data, old, new):
    if data.count(old) != 1:
        raise ValueError("fixture anchor changed")
    return data.replace(old, new, 1)


def sources():
    spx = once((AILANG / "square.spx").read_bytes(), SPX_EXTRA, b"")
    ail = once((AILANG / "square.ail").read_bytes(), AIL_EXTRA, b"")
    result = {}
    for name, (clause, _, _) in CASES.items():
        result[name] = (
            once(spx, b"ensures result >= 0", b"ensures " + clause),
            once(ail, b"ensures { result >= 0 }", b"ensures { " + clause + b" }"),
        )
    return result


def invoke(command, timeout):
    try:
        code, out, err, elapsed, tree, leader = session.fresh(command, timeout)
    except ValueError as error:
        return {"category": "incomplete", "reason": str(error)}
    return {"exit": code, "stdout": out, "stderr": err, "wall_ns": elapsed,
            "sampled_tree_peak_kib": tree, "leader_wait4_peak_kib": leader}


def public(run):
    if run.get("category") == "incomplete":
        return run
    return {key: value for key, value in run.items() if key not in ("stdout", "stderr")} | {
        "stdout_sha256": session.digest(run["stdout"]),
        "stderr_sha256": session.digest(run["stderr"]),
    }


def spx_result(run, source, compiler_hash, expected):
    if run.get("category") == "incomplete":
        return public(run)
    if run["stderr"]:
        raise ValueError("SEMAPRAX diagnostic on proof route")
    report = json.loads(run["stdout"])
    analysis = report["analysis"]
    rows = analysis["functions"]
    if (report["authority"] != "none" or report["source"] != session.digest(source)
            or report["compiler"] != compiler_hash or len(rows) != 1
            or rows[0]["id"] != "square.bounded" or analysis["templates"]
            or analysis["scope"]["excluded"] != ["app.main"]):
        raise ValueError("SEMAPRAX proof binding or coverage mismatch")
    status = report["status"]
    if status not in ("proved", "refuted", "incomplete"):
        raise ValueError("unexpected SEMAPRAX status")
    if status == "proved" and rows[0]["status"] != "proved":
        raise ValueError("partial proof cannot be marked proved")
    replay = None
    if status == "refuted":
        replay = rows[0]["witness"]["replay"]
        if (replay["mode"] != "interpreter_trace"
                or replay["status"]["domain_id"] != "semaprax.contract.v1"
                or replay["status"]["code"] != 2 or "ensures.0" not in replay["clause"]):
            raise ValueError("refutation was not replayed against the checked program")
    if run["exit"] != {"proved": 0, "refuted": 3, "incomplete": 4}[status]:
        raise ValueError("SEMAPRAX status and exit disagree")
    return public(run) | {"category": status, "matches_expected": status == expected,
                          "denominator": len(rows), "function_status": rows[0]["status"],
                          "runtime_replay": replay, "tool_inventory": report["tools"]}


def module_warning(source):
    path = str(source.with_suffix("")).lstrip("/")
    return (
        f"WARNING MOD010 (temp-path): module 'square' does not match canonical path '{path}'\n"
        "  Auto-relaxed for temporary directory. For strict checking, move file outside temp directory.\n"
    ).encode()


def ail_result(run, expected, source=None):
    if run.get("category") == "incomplete":
        return public(run)
    if run["stderr"] and (source is None or run["stderr"] != module_warning(source)):
        return public(run) | {"category": "incomplete", "reason": "AILANG wrote diagnostics"}
    report = json.loads(run["stdout"])
    if report["numeric_model"]["int_overflow"] != "checked":
        raise ValueError("AILANG did not select checked integer model")
    counts = {key: report[key] for key in ("verified", "counterexample", "inconclusive", "skipped", "errors")}
    if (report["obligations"] != 1 or len(report["results"]) != 1
            or sum(counts.values()) != 1 or report["results"][0]["function"] != "bounded"):
        return public(run) | {"category": "incomplete", "reason": "partial obligation inventory",
                              "counts": counts, "reported_obligations": report["obligations"]}
    outcome = report["outcome"]
    if outcome == "verified" and (run["exit"] != 0 or counts["verified"] != 1):
        raise ValueError("AILANG proof status and exit disagree")
    if outcome == "counterexample" and (run["exit"] != 1 or counts["counterexample"] != 1):
        raise ValueError("AILANG refutation status and exit disagree")
    if outcome not in ("verified", "counterexample"):
        return public(run) | {"category": "incomplete", "reported_outcome": outcome,
                              "counts": counts, "denominator": 1}
    return public(run) | {"category": outcome, "matches_expected": outcome == expected,
                          "denominator": 1, "counts": counts,
                          "runtime_replay": "not_performed", "temporary_module_warning": bool(run["stderr"]),
                          "numeric_model": report["numeric_model"]}


def uniqueness(run, expected, source, compiler_hash):
    if run.get("category") == "incomplete":
        return public(run)
    if run["stderr"]:
        raise ValueError("uniqueness diagnostic")
    report = json.loads(run["stdout"])
    rows = report["functions"]
    decision = report["uniqueness"]
    if (report["authority"] != "none" or report["source"] != session.digest(source)
            or report["compiler"] != compiler_hash or report["templates"]
            or len(rows) != 1 or rows[0]["id"] != "square.bounded"
            or rows[0]["status"] != "proved" or decision["id"] != "square.bounded"):
        raise ValueError("uniqueness body coverage mismatch")
    status = decision["status"]
    if status == "unique":
        if run["exit"] != 0 or report["status"] != "proved" or decision["witness"] is not None:
            raise ValueError("unique status mismatch")
    elif status == "ambiguous":
        witness = decision["witness"]
        if (run["exit"] != 3 or report["status"] != "refuted" or len(witness["answers"]) != 2
                or witness["answers"][0] == witness["answers"][1]):
            raise ValueError("ambiguous status mismatch")
    else:
        return public(run) | {"category": "incomplete", "reported_status": status}
    return public(run) | {"category": status, "matches_expected": status == expected,
                          "witness": decision["witness"], "tool_inventory": report["tools"]}


def receipt_control(run, code, output, label):
    if run.get("category") == "incomplete":
        return "incomplete"
    if run["exit"] != code or run["stdout"] != output or (code == 0 and run["stderr"]):
        raise ValueError(f"{label} receipt control disagreed")
    if code == 2 and b"stale or changed receipt" not in run["stderr"]:
        raise ValueError(f"{label} was refused for a different reason")
    return "accepted" if code == 0 else "refused"


def main():
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for flag in ("compiler", "ailang", "python", "scratch"):
        p.add_argument("--" + flag, required=True, type=Path)
    p.add_argument("--ailang-wrapper", type=Path, help="absolute Bash launcher for sandboxed AILANG")
    p.add_argument("--timeout", type=int, default=120)
    args = p.parse_args()
    if not 1 <= args.timeout <= 300 or sys.platform not in ("darwin", "linux"):
        p.error("timeout must be 1..300 seconds on a wait4 host")
    compiler, ail, python = args.compiler, args.ailang, args.python
    if not all(path.is_absolute() and path.is_file() for path in (compiler, ail, python)):
        p.error("tool paths must name existing files")
    scratch = args.scratch.resolve(strict=True)
    if not scratch.is_dir() or any(scratch.iterdir()):
        p.error("scratch must be a new empty directory")
    os.environ["TMPDIR"] = str(scratch)
    z3 = shutil.which("z3")
    if not z3:
        p.error("AILANG solver z3 must be on PATH")
    inputs = [compiler, ail, python, Path(z3).resolve(), SESSION, VERIFY,
              AILANG / "square.spx", AILANG / "square.ail", Path(__file__).resolve()]
    launch = []
    if args.ailang_wrapper:
        if not args.ailang_wrapper.is_absolute() or not args.ailang_wrapper.is_file():
            p.error("the launcher must be an absolute file")
        inputs.append(args.ailang_wrapper)
        launch = ["/bin/bash", str(args.ailang_wrapper)]
    identities = {str(index): sha(path) for index, path in enumerate(inputs)}
    version = invoke([*launch, str(ail), "--version"], args.timeout)
    if (version.get("exit") != 0 or version.get("stderr")
            or not version.get("stdout", b"").startswith(b"AILANG v1.10.0")):
        raise ValueError("AILANG v1.10.0 required")
    z3_version = invoke([z3, "-version"], args.timeout)
    if z3_version.get("exit") != 0 or z3_version.get("stderr"):
        raise ValueError("PATH z3 version unavailable")
    variants = sources()
    spx_path, ail_path, receipt = scratch / "square.spx", scratch / "square.ail", scratch / "full.json"
    work = scratch / "compiler-work"
    work.mkdir()
    cases = {}
    inventory = None
    for name, (spx, ail_source) in variants.items():
        spx_path.write_bytes(spx)
        ail_path.write_bytes(ail_source)
        expected_spx, expected_ail = CASES[name][1:]
        command = [str(compiler), "verify", "--contracts", str(spx_path), "--solver", str(python),
                   "--scratch", str(work), "--timeout-ms", str(args.timeout * 1000), "--full"]
        s = invoke(command, args.timeout + 5)
        a = invoke([*launch, str(ail), "verify", "--json", "--strict", "--int-model=int64", str(ail_path)], args.timeout)
        observation = {"source": {"semaprax": session.digest(spx), "ailang": session.digest(ail_source)},
                       "semaprax": spx_result(s, spx, identities["0"], expected_spx),
                       "ailang": ail_result(a, expected_ail, ail_path)}
        if observation["semaprax"].get("tool_inventory") is not None:
            current = observation["semaprax"]["tool_inventory"]
            if inventory is not None and current != inventory:
                raise ValueError("SEMAPRAX solver inventory changed")
            inventory = current
        if name == "exact" and observation["semaprax"].get("category") == "proved":
            receipt.write_bytes(s["stdout"])
            replay = invoke(command + ["--replay", str(receipt)], args.timeout + 5)
            unchanged = receipt_control(replay, 0, s["stdout"], "unchanged")
            spx_path.write_bytes(variants["false"][0])
            stale = invoke(command + ["--replay", str(receipt)], args.timeout + 5)
            stale_contract = receipt_control(stale, 2, b"", "altered contract")
            mutated = once(spx, b"    d.count * d.count\n", b"    0\n")
            spx_path.write_bytes(mutated)
            stale_body = invoke(command + ["--replay", str(receipt)], args.timeout + 5)
            stale_body_result = receipt_control(stale_body, 2, b"", "altered body")
            broken = invoke(command, args.timeout + 5)
            control = spx_result(broken, mutated, identities["0"], "refuted")
            if control.get("category") not in ("refuted", "incomplete"):
                raise ValueError("altered body did not produce replayed refutation")
            observation["receipt_controls"] = {"unchanged": unchanged, "altered_contract": stale_contract,
                                                "altered_body": stale_body_result, "altered_body_proof": control}
            spx_path.write_bytes(spx)
        if name in ("exact", "weak") and observation["semaprax"].get("category") == "proved":
            unique_command = [str(python), "-I", "-B", str(VERIFY), "--record-contracts",
                              "--source", str(spx_path), "--compiler", str(compiler),
                              "--scratch", str(work), "--unique-result", "square.bounded"]
            observation["semaprax_uniqueness"] = uniqueness(
                invoke(unique_command, args.timeout), "unique" if name == "exact" else "ambiguous",
                spx, identities["0"])
        if spx_path.read_bytes() != spx or ail_path.read_bytes() != ail_source:
            raise ValueError("source changed during measurement")
        cases[name] = observation
    if {str(index): sha(path) for index, path in enumerate(inputs)} != identities:
        raise ValueError("tool or fixture changed")
    result = {"schema": "semaprax.matched-proof-obligations.v1", "authority": "none",
              "tools": dict(zip(("compiler", "ailang", "python", "ailang_z3", "meter", "verifier_entry", "spx_fixture", "ail_fixture", "runner", "ailang_wrapper"), identities.values())),
              "ailang_version": version["stdout"].decode().strip(),
              "path_z3_version": z3_version["stdout"].decode().strip(),
              "budgets": {"outer_timeout_seconds": args.timeout, "spx_internal_timeout_ms": args.timeout * 1000,
                          "stdout_stderr_limit_bytes_each": session.LIMIT},
              "cases": cases,
              "scope": {"paired_obligations": 3, "category": "checked record arithmetic",
                        "weak_contract_uniqueness": "SEMAPRAX only", "ailang_witness_replay": "not performed",
                        "other_issue_categories": "not measured"}}
    print(json.dumps(result, sort_keys=True, indent=2))


if __name__ == "__main__":
    main()
