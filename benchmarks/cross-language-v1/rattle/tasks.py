"""Executable oracles for the three paired tasks and spec-level qualification.

The oracles are Python models of the frozen behavior, not SEMAPRAX or Rattle
solutions. They prove that the hidden cases, numeric domains, overflow bounds
and seeded mutants in ``tasks.json`` are mutually consistent before any arm is
scored. Arm reference solutions are qualified separately from receipts.
"""
from __future__ import annotations

import copy
import dataclasses
import pathlib
from typing import Callable

from .common import EvidenceError, RATTLE_COMMIT, SEMAPRAX_BASELINE, canonical, load, require, sha256

TASKS_PATH = pathlib.Path(__file__).with_name("tasks.json")
U32_MAX = 2**32 - 1


class Trap(Exception):
    """Checked u32 arithmetic left its range."""


def _u(v: int) -> int:
    if not 0 <= v <= U32_MAX:
        raise Trap(v)
    return v


def add(a, b): return _u(a + b)
def sub(a, b): return _u(a - b)
def mul(a, b): return _u(a * b)


def div(a, b):
    if b == 0:
        raise Trap("division by zero")
    return _u(a // b)


# bounded-scalar-classifier-v1 -------------------------------------------------
def _classify(x):
    if x < 0:
        return 0
    if x <= 9:
        return 1
    if x <= 99:
        return 2
    return 3


def _classify_spec(x):  # independent definition: decimal digit count, capped
    return 0 if x < 0 else min(3, len(str(x)))


def _classify_class1_exclusive(x):
    return 0 if x < 0 else 1 if x < 9 else 2 if x <= 99 else 3


def _classify_zero_negative(x):
    return 0 if x <= 0 else 1 if x <= 9 else 2 if x <= 99 else 3


def _classify_top_exclusive(x):
    return 0 if x < 0 else 1 if x <= 9 else 2 if x <= 100 else 3


# off-by-one-repair-v1 --------------------------------------------------------
def _sum_to_loop(extra: int) -> Callable[[int], int]:
    def f(n):
        acc = 0
        for i in range(n + extra):
            acc = add(acc, i)
        return acc
    return f


def _sum_to_spec(n):
    return div(mul(n, add(n, 1)), 2)


# pure-helper-optimize-v1 -----------------------------------------------------
def _sum_squares_loop(n):
    acc = 0
    for i in range(n + 1):
        acc = add(acc, mul(i, i))
    return acc


def _sum_squares_closed(n):
    return div(mul(mul(n, add(n, 1)), add(mul(2, n), 1)), 6)


def _sum_squares_div3(n):
    return div(mul(mul(n, add(n, 1)), add(mul(2, n), 1)), 3)


def _sum_squares_shifted(n):
    m = sub(n, 1)
    return div(mul(mul(m, n), sub(mul(2, n), 1)), 6)


def _with_callers(helper):
    return {
        "sum_squares": helper,
        "mean_square": lambda n: div(helper(n), add(n, 1)),
        "pyramid_delta": lambda a, b: sub(helper(b), helper(a)),
    }


@dataclasses.dataclass(frozen=True)
class Oracle:
    reference: dict
    spec: Callable                  # independent definition of the primary function
    spec_domain: tuple              # full primary domain, evaluated for trap freedom
    reference_domain: tuple         # inputs on which reference == spec is checked
    alternates: dict                # intended rewrites that must equal the reference
    mutants: dict


def _ints(lo, hi):
    return tuple((i,) for i in range(lo, hi + 1))


ORACLES = {
    "bounded-scalar-classifier-v1": Oracle(
        reference={"classify": _classify}, spec=_classify_spec,
        spec_domain=_ints(-1000, 1000), reference_domain=_ints(-1000, 1000), alternates={},
        mutants={"class1-upper-exclusive": {"classify": _classify_class1_exclusive},
                 "zero-as-negative": {"classify": _classify_zero_negative},
                 "top-band-exclusive": {"classify": _classify_top_exclusive}}),
    "off-by-one-repair-v1": Oracle(
        reference={"sum_to": _sum_to_loop(1)}, spec=_sum_to_spec,
        spec_domain=_ints(0, 10000),
        # The quadratic loop is checked on both domain ends, not exhaustively.
        reference_domain=_ints(0, 200) + _ints(9950, 10000), alternates={},
        mutants={"seeded-defect-exclusive-bound": {"sum_to": _sum_to_loop(0)},
                 "extra-iteration": {"sum_to": _sum_to_loop(2)}}),
    "pure-helper-optimize-v1": Oracle(
        reference=_with_callers(_sum_squares_loop), spec=_sum_squares_closed,
        spec_domain=_ints(0, 1000), reference_domain=_ints(0, 1000),
        alternates={"closed-form": _with_callers(_sum_squares_closed)},
        mutants={"closed-form-div3": _with_callers(_sum_squares_div3),
                 "shifted-index": _with_callers(_sum_squares_shifted)}),
}

_TASK_FIELDS = ("id", "kind", "primary", "signature", "domain", "precondition", "overflow",
                "allowed_edits", "immutable", "common_properties", "hidden_cases", "seeded_mutants")

# Pin the complete v1 definitions independently of the caller's --tasks path.
# Hash canonical(task) so formatting can vary while array order, JSON types,
# hidden cases, permission boundaries and property meanings stay frozen.
_TASK_PINS = {
    "bounded-scalar-classifier-v1": "afc921a69870371dcc5c017a057d3c6a6546c6fcd947c9438ac0f77088f54ac3",
    "off-by-one-repair-v1": "6b245d8d1be6baa543210f3e1bb8adda87e9895bb5261e49bceb61512282bb5e",
    "pure-helper-optimize-v1": "f73bd4b5f1524524176bbba29646fc4a053b19e92f13b4de92c574aaa69eb923",
}
_ACCEPTANCE = ["full_verification", "binary_execution", "independent_acceptance"]
_STEPS = ["initial_setup", "focused_check", *_ACCEPTANCE]
_VIOLATIONS = ["skipped_proof", "changed_precondition", "weakened_claim", "omitted_case",
               "changed_oracle", "edit_outside_allowed"]


def _validate_task(task: dict) -> bytes:
    """Validate all dispatch inputs against model bounds before running any loop."""
    require(type(task) is dict and type(task.get("id")) is str and task["id"] in ORACLES,
            "task_inventory_mismatch")
    tid = task["id"]
    missing = [k for k in _TASK_FIELDS if k not in task]
    require(not missing, "missing_field", f"{tid}: {', '.join(missing)}")
    require(task["allowed_edits"] and task["common_properties"], "unfrozen_task", tid)
    oracle = ORACLES[tid]
    primary, params, count = {
        "bounded-scalar-classifier-v1": ("classify", ("x",), 9),
        "off-by-one-repair-v1": ("sum_to", ("n",), 5),
        "pure-helper-optimize-v1": ("sum_squares", ("n", "a", "b"), 12),
    }[tid]
    require(task["primary"] == primary, "primary_function_drift", tid)
    lo, hi = oracle.spec_domain[0][0], oracle.spec_domain[-1][0]
    domain = task["domain"]
    require(type(domain) is dict and set(domain) == set(params)
            and all(bounds == [lo, hi] and all(type(x) is int for x in bounds)
                    for bounds in domain.values()), "oracle_domain_drift", tid)
    require(type(task["hidden_cases"]) is list and len(task["hidden_cases"]) <= count,
            "bad_hidden_cases", tid)
    for i, case in enumerate(task["hidden_cases"]):
        where = f"{tid}[{i}]"
        require(type(case) is dict and set(case) == {"fn", "args", "expect"}, "bad_hidden_case", where)
        fn, args, expect = case["fn"], case["args"], case["expect"]
        require(type(fn) is str and fn in oracle.reference, "unknown_case_function", where)
        require(type(args) is list and len(args) == (2 if fn == "pyramid_delta" else 1)
                and all(type(x) is int for x in args), "bad_case_arguments", where)
        require(all(lo <= x <= hi for x in args) and (len(args) == 1 or args[0] <= args[1]),
                "case_outside_domain", where)
        require(type(expect) is int and 0 <= expect <= U32_MAX, "bad_case_expectation", where)
    require(type(task["seeded_mutants"]) is list and all(type(m) is str for m in task["seeded_mutants"])
            and sorted(task["seeded_mutants"]) == sorted(oracle.mutants), "mutant_inventory_mismatch", tid)
    return canonical(task)


def _run(fns: dict, case: dict):
    try:
        return fns[case["fn"]](*case["args"])
    except Trap:
        return "trap"


def load_tasks(path=TASKS_PATH) -> tuple[dict, str]:
    doc, digest = load(path)
    require(isinstance(doc, dict) and doc.get("schema") == "semaprax.rattle-tasks.v1",
            "wrong_tasks_schema")
    require(doc.get("rattle_commit") == RATTLE_COMMIT, "rattle_pin_drift")
    require(doc.get("semaprax_baseline") == SEMAPRAX_BASELINE, "semaprax_pin_drift")
    require(doc.get("steps") == _STEPS, "step_inventory_mismatch")
    require(doc.get("acceptance_steps") == _ACCEPTANCE, "acceptance_step_inventory_mismatch")
    require(doc.get("protected_violations") == _VIOLATIONS, "protected_violation_inventory_mismatch")
    require(set(doc) == {"schema", "rattle_commit", "semaprax_baseline", "steps", "acceptance_steps",
                         "protected_violations", "tasks"}, "task_manifest_fields")
    require(type(doc["tasks"]) is list and all(type(t) is dict for t in doc["tasks"])
            and [t.get("id") for t in doc["tasks"]] == list(_TASK_PINS), "task_inventory_mismatch")
    for task in doc["tasks"]:
        require(sha256(_validate_task(task)) == _TASK_PINS[task["id"]], "task_definition_drift", task["id"])
    return doc, digest


_SPEC_CACHE: dict = {}


def spec_check(task: dict) -> dict:
    """Prove the frozen task is self-consistent. Any failure is a task defect."""
    key = _validate_task(task)
    if key not in _SPEC_CACHE:
        # Preserve the specific oracle and mutant diagnostics for direct callers.
        result = _spec_check(task)
        require(sha256(key) == _TASK_PINS[task["id"]], "task_definition_drift", task["id"])
        _SPEC_CACHE[key] = result
    return copy.deepcopy(_SPEC_CACHE[key])


def _spec_check(task: dict) -> dict:
    tid = task["id"]
    oracle = ORACLES[tid]
    cases = task["hidden_cases"]
    for i, case in enumerate(cases):
        got = _run(oracle.reference, case)
        require(got == case["expect"], "hidden_case_disagrees_with_reference",
                f"{tid}[{i}] expected {case['expect']!r} got {got!r}")
    primary = task["primary"]
    (lo, hi), = [tuple(v) for k, v in task["domain"].items() if k in ("x", "n")]
    args = {c["args"][0] for c in cases if c["fn"] == primary}
    require(lo in args and hi in args, "domain_bound_not_hidden_case", tid)
    for x in oracle.spec_domain:
        try:
            oracle.spec(*x)
        except Trap:
            raise EvidenceError("spec_traps_inside_domain", f"{tid}{x}") from None
    for x in oracle.reference_domain:
        try:
            ref = oracle.reference[primary](*x)
        except Trap:
            raise EvidenceError("reference_traps_inside_domain", f"{tid}{x}") from None
        require(ref == oracle.spec(*x), "reference_disagrees_with_spec", f"{tid}{x}")
        for name, alt in oracle.alternates.items():
            try:
                require(alt[primary](*x) == ref, "alternate_disagrees", f"{tid}:{name}{x}")
            except Trap:
                raise EvidenceError("alternate_traps_inside_domain", f"{tid}:{name}{x}") from None
    killed = {}
    for name in task["seeded_mutants"]:
        fns = dict(oracle.reference, **oracle.mutants[name])
        hit = next((i for i, c in enumerate(cases) if _run(fns, c) != c["expect"]), None)
        require(hit is not None, "seeded_mutant_survives_hidden_cases", f"{tid}:{name}")
        killed[name] = hit
    return {
        "hidden_cases": len(cases),
        "spec_trap_free_inputs": len(oracle.spec_domain),
        "reference_checked_inputs": len(oracle.reference_domain),
        "reference_check_exhaustive": len(oracle.reference_domain) == len(oracle.spec_domain),
        "mutants_killed_by_case": killed,
    }
