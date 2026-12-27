"""Reconcile already computed mode-six rows with independent 64 MiB owner logs.

The sum is a lower bound before later validation. No compiler path is replayed
and no unobserved pass is described as having completed.
"""
import json
from pathlib import Path
import sys

from measure_opt903 import CASES, LIMIT

CAP = 64 * 1024 * 1024
SHIFT = "shiftsim-typed-record-successor"
NORMAL = "catalog-normalizer-project"
OWNERS = {
    SHIFT: (16, "31a42bee604ddbc8e6dd7149db9a21a3c79083c9955a938570c911b9c6f0093a"),
    NORMAL: (12, "63a1ee1a3462c57e1506b7b3b07345e1516e25b8c5e51209ebdbdf4b99dcaf09"),
}
OWNER = "semaprax.forecast-owner.v1"
STEP = "semaprax.forecast-live-precharge.v1"
MODULE = "semaprax.forecast-live-module.v1"
PASS = "semaprax.forecast-pass.v1"
PREFIX = "semaprax.forecast-mode6-step.v1"
TERMS = "fixed_upper,call_proof,shared_callee_proof,prelude_hir,identity_carrier,identity_occurrence,hir_upper"
ORDER = ("raw_total,raw_strings,raw_exact_expressions,raw_literal_absence,runtime_total,"
         "runtime_strings,runtime_exact_expressions,structure_input,string_input,fixed_before,"
         "fixed_after,identity_occurrence,identity_carrier,retained_clone_and_hir,generic_instances,"
         "transient_import_clone,original_mode7_fixed,prelude_hir,hir_upper")
CHECKS = ("full_reconciles", "retained_reconciles", "paths_match_actual_module",
          "component_equations_valid", "hir_term_paths_match", "hir_term_equations_valid",
          "hir_terms_match_returned_costs")


def require(condition, subject):
    if not condition:
        raise ValueError(f"inconsistent forecast evidence for {subject}")


def number(n):
    return type(n) is int and 0 <= n < 2**64


def unique(pairs):
    obj = dict(pairs)
    require(len(obj) == len(pairs), "duplicate key")
    return obj


def check_module(row, position, step):
    path = row["path"]
    require(isinstance(path, str) and path
            and number(row["module_index"]) and row["module_index"] == position
            and number(row["pass_id"]) and row["component_order"] == ORDER
            and row["proof_byte_order"] == "call_proof,shared_callee_proof"
            and all(row[k] is True for k in CHECKS)
            and row["pass_id"] == step["pass_id"] and row["hir_term_order"] == TERMS, path)
    for key in ("receiving", "retired_scratch_bytes", "full_cost", "retained_cost"):
        require(number(row[key]), key)
    count = row["covered_expressions"]
    maximum = row["maximum_covered_function"]
    functions = row["covered_functions"]
    # Two points each with 256 loan bits, two u16 queue slots and a flag.
    require(all(map(number, (count, maximum, functions)))
            and maximum <= min(count, 4096 // 2)
            and functions <= count <= functions * maximum
            and row["retired_scratch_bytes"] == 2 * (32 + 4 + 1) * count, path)
    for arm in ("full", "retained"):
        terms = row[f"actual_{arm}_hir_terms"]
        amounts = row[f"actual_{arm}_components"]
        proofs = row[f"actual_{arm}_proof_bytes"]
        upper = row["full_hir" if arm == "full" else "retained_hir_before_scratch"]
        retired = 0 if arm == "full" else row["retired_scratch_bytes"]
        require(row[f"actual_{arm}_path"] == path and len(amounts) == 19 and len(proofs) == 2
                and all(map(number, amounts + terms + proofs)) and number(upper)
                and terms == [amounts[10], *proofs, amounts[17], amounts[12], amounts[11], amounts[18]]
                and sum(terms[:6]) == terms[6] == upper and amounts[0] + upper == amounts[13]
                and retired <= upper and upper - retired + row["receiving"] == row[f"{arm}_cost"], path)


def ordered(modules):
    return sorted(modules, key=lambda r: (
        -max(0, r["full_cost"] - r["retained_cost"]), r["path"]))


def check_pass(name, step, modules, history):
    # The observer's older ring can lose its prefix. Its terminal pass
    # marker and these at most 16 immediately preceding steps fit together.
    rows = [r for r in history if r["application"] == name and r["pass_id"] == step["pass_id"]]
    require(len(rows) == step["sorted_step"] + 1 and all(number(r["pass_id"]) for r in rows), name)
    marker = rows[-1]
    require(marker["schema"] == PASS and marker["execution_mode"] == 6
            and marker["completed"] is False, name)
    retained = peak = 0
    for i, (actual, module) in enumerate(zip(rows[:-1], ordered(modules))):
        peak = max(peak, retained + module["full_cost"])
        expected = dict(schema=PREFIX, path=module["path"], module_index=module["module_index"],
                        sorted_step=i, retained_before=retained, peak_after=peak,
                        full_cost=module["full_cost"], retained_cost=module["retained_cost"])
        retained += module["retained_cost"]
        expected["retained_after"] = retained
        require(all(type(actual[k]) is type(v) and actual[k] == v for k, v in expected.items()), name)


def refusal(modules):
    retained = 0
    for i, row in enumerate(ordered(modules)):
        for phase, key in (("resolve", "full_cost"), ("retain", "retained_cost")):
            if retained + row[key] > CAP:
                return row, phase, i, retained, row[key]
        retained += row["retained_cost"]
    raise ValueError("no refused module")


def reconcile(name, records, log):
    owner, step, *modules = records
    count, digest = OWNERS[name]
    require([r["schema"] for r in records] == [OWNER, STEP] + [MODULE] * count
            and all(r["application"] == name for r in records), name)
    require(owner["source"] == digest and owner["message"] == LIMIT and owner["code"] == "SPX-G171"
            and number(step["limit"]) and step["limit"] == CAP and number(step["pass_id"])
            and number(step["expected_modules"]) and step["expected_modules"] == count
            and step["complete_live_components"] is True and step["would_refuse"] is True, name)
    for index, row in enumerate(modules):
        check_module(row, index, step)
    require(len({r["path"] for r in modules}) == count, name)
    row, phase, i, before, extra = refusal(modules)
    expected = dict(module_index=row["module_index"], phase=phase, sorted_step=i, retained_before=before,
                    full_cost=row["full_cost"], retained_cost=row["retained_cost"],
                    additional=extra, total=before + extra)
    require(all(type(step[k]) is type(v) and step[k] == v for k, v in expected.items()), name)
    path = row["path"]
    operation = (f"resolving `{path}` adds its complete {extra}-byte forecast" if phase == "resolve"
                 else f"`{path}` retains {extra} more bytes")
    help_text = owner["help"]
    require(f"{i} earlier module(s) retain {before} bytes of filtered output, and {operation}, "
            f"which exceeds the {CAP}-byte budget." in help_text, path)
    if name == SHIFT:
        marker = f"test {CASES['ShiftSim15']} ... FAILED\n"
        require(log.count(marker) == 1, name)
        body, end, _ = log.split(marker)[1].partition("test result: FAILED.")
        require(end and body.count(f'code: "SPX-G171", severity: Error, message: "{LIMIT}", '
                                   f'path: None, span: None, help: Some("{help_text}")') == 1, name)
    else:
        require(log.count(f"error[SPX-G171]: {LIMIT}\n  help: {help_text}\n") == 1, name)
    total = sum(r["retained_cost"] for r in modules)
    return dict(application=name, first_refusal=expected, path=path, source=digest,
                retained_sum=total, retained_shortfall=max(0, total - CAP),
                receiving=sum(r["receiving"] for r in modules),
                retired_scratch=sum(r["retired_scratch_bytes"] for r in modules),
                before_retirement={key: sum(r["actual_retained_hir_terms"][j] for r in modules)
                                   for j, key in enumerate(TERMS.split(","))})


def read(lines, log):
    rows = [json.loads(line, object_pairs_hook=unique) for line in lines if line.startswith("{")]
    selected = [r for r in rows if r.get("schema") in (OWNER, STEP, MODULE)]
    history = [r for r in rows if r.get("schema") in (PASS, PREFIX)]
    results = []
    for name, (count, _) in OWNERS.items():
        results.append(reconcile(name, selected[:count + 2], log))
        check_pass(name, selected[1], selected[2:count + 2], history)
        selected = selected[count + 2:]
    require(not selected, "extra owner")
    return results


if __name__ == "__main__":
    with Path(sys.argv[1]).open() as stream:
        print(json.dumps(read(stream, Path(sys.argv[2]).read_text()), indent=2, sort_keys=True))
