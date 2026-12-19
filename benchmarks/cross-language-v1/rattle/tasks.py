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

from .common import EvidenceError, RATTLE_COMMIT, SEMAPRAX_BASELINE, canonical, load, require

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
    require(set(doc.get("acceptance_steps", [])) <= set(doc.get("steps", [])), "acceptance_step_undeclared")
    ids = [t.get("id") for t in doc.get("tasks", [])]
    require(len(ids) == 3 and sorted(ids) == sorted(ORACLES), "task_inventory_mismatch", repr(ids))
    for task in doc["tasks"]:
        missing = [k for k in _TASK_FIELDS if k not in task]
        require(not missing, "missing_field", f"{task['id']}: {', '.join(missing)}")
        require(task["allowed_edits"] and task["common_properties"], "unfrozen_task", task["id"])
    return doc, digest


_SPEC_CACHE: dict = {}


def spec_check(task: dict) -> dict:
    """Prove the frozen task is self-consistent. Any failure is a task defect."""
    key = canonical(task)
    if key not in _SPEC_CACHE:
        _SPEC_CACHE[key] = _spec_check(task)
    return copy.deepcopy(_SPEC_CACHE[key])


def _spec_check(task: dict) -> dict:
    tid = task["id"]
    oracle = ORACLES[tid]
    cases = task["hidden_cases"]
    for i, case in enumerate(cases):
        require(case["fn"] in oracle.reference, "unknown_case_function", f"{tid}[{i}]")
        got = _run(oracle.reference, case)
        require(got == case["expect"], "hidden_case_disagrees_with_reference",
                f"{tid}[{i}] expected {case['expect']!r} got {got!r}")
    primary = task["primary"]
    (lo, hi), = [tuple(v) for k, v in task["domain"].items() if k in ("x", "n")]
    args = {c["args"][0] for c in cases if c["fn"] == primary}
    require(lo in args and hi in args, "domain_bound_not_hidden_case", tid)
    require(oracle.spec_domain[0] == (lo,) and oracle.spec_domain[-1] == (hi,), "oracle_domain_drift", tid)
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
    require(sorted(task["seeded_mutants"]) == sorted(oracle.mutants), "mutant_inventory_mismatch", tid)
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
