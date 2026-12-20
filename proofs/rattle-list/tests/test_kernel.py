"""Real pinned-kernel evidence. Requires RATTLE_LIST_LEAN=<absolute Lean 4.34.0 binary>.

Skips without it unless RATTLE_LIST_REQUIRE_TOOLS=1, which turns the skip into a failure.
"""
import os
import pathlib
import sys
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))

import auto  # noqa: E402
import kernel  # noqa: E402
import spxlist  # noqa: E402
from spxlist import NAMESPACE, Refusal  # noqa: E402

LEAN = os.environ.get("RATTLE_LIST_LEAN")
SUPPLIED = auto.load_supplied(ROOT / "proof" / "supplied-steps.json")


def setUpModule():
    if not LEAN:
        if os.environ.get("RATTLE_LIST_REQUIRE_TOOLS") == "1":
            raise RuntimeError("RATTLE_LIST_REQUIRE_TOOLS=1 but RATTLE_LIST_LEAN is unset")
        raise unittest.SkipTest("set RATTLE_LIST_LEAN to an absolute Lean 4.34.0 binary")


def refusal(fn, *args):
    try:
        fn(*args)
    except Refusal as caught:
        return caught.code
    return None


class PinnedKernel(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.source = spxlist.check_fixture()
        cls.theorems = spxlist.load_statements()
        cls.module = kernel.hand_module(cls.theorems)
        cls.certificate = kernel.prove(kernel.Lean(LEAN), cls.source, cls.theorems, cls.module)

    def test_toolchain_is_pinned(self):
        lean = kernel.Lean(LEAN)
        lean.ensure_pinned()
        self.assertRegex(lean.version_line, kernel.VERSION_LINE)

    def test_hand_module_proves_every_fixed_theorem_with_standard_axioms(self):
        self.assertEqual([name for name, _ in self.certificate["axioms"]], kernel.qualified(self.theorems))
        for _, axioms in self.certificate["axioms"]:
            self.assertTrue(set(axioms) <= set(kernel.STANDARD_AXIOMS))
        self.assertEqual(self.certificate["proof_module"]["provenance"]["reverse_eq"], "protected:law08")

    def test_certificate_replays_against_the_current_module(self):
        kernel.replay(kernel.Lean(LEAN), self.certificate, self.source, self.theorems, self.module)

    def test_other_module_is_refused_before_any_kernel_process(self):
        lean = kernel.Lean(LEAN)
        tactics = dict(self.module["tactics"], reverse_fast_length="simp [reverse_fast_eq, reverse_length]")
        other = kernel.build_module("hand", tactics, self.module["provenance"])
        self.assertEqual(refusal(kernel.replay, lean, self.certificate, self.source, self.theorems, other),
                         "module_differs_from_certificate")
        self.assertEqual(lean.processes, 0)

    def test_missing_axiom_report_from_a_real_run_is_refused(self):
        document = self.certificate["lean_source"].replace("#print axioms reverse_fast_eq\n", "")
        run = kernel.Lean(LEAN).check(document)
        self.assertEqual(refusal(kernel.parse_report, kernel.qualified(self.theorems), run), "missing_theorem")


class Automation(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.source = spxlist.check_fixture()
        cls.theorems = spxlist.load_statements()

    def test_routine_search_leaves_a_genuine_deterministic_residual(self):
        first = auto.search(kernel.Lean(LEAN), self.source, self.theorems)
        second = auto.search(kernel.Lean(LEAN), self.source, self.theorems)
        self.assertFalse(first["complete"])
        self.assertEqual(first["residuals"], second["residuals"])
        self.assertEqual(first["tactics"], second["tactics"])
        residual = first["residuals"][0]
        self.assertEqual(residual["goal"], f"{NAMESPACE}.reverse_onto_eq")
        self.assertEqual(residual["verdict"], "exhausted_search")
        self.assertEqual([lemma["id"] for lemma in residual["available_lemmas"]],
                         [f"{NAMESPACE}.{name}" for name in spxlist.PROTECTED_NAMES])
        self.assertTrue(all(attempt["outcome"] == "failed" for attempt in residual["attempts"]))
        self.assertTrue(all(r["verdict"] == "exhausted_search" for r in first["residuals"]))
        for name in spxlist.PROTECTED_NAMES:
            self.assertTrue(first["provenance"][name].startswith("generated:"), name)

    def test_one_supplied_step_completes_a_certified_candidate_module(self):
        lean = kernel.Lean(LEAN)
        result = auto.search(lean, self.source, self.theorems, SUPPLIED)
        self.assertTrue(result["complete"], result["residuals"])
        self.assertEqual(result["provenance"]["reverse_onto_eq"], "supplied")
        self.assertEqual(result["counters"]["supplied_steps_consumed"], 1)
        module = kernel.build_module("auto", result["tactics"], result["provenance"])
        certificate = kernel.prove(lean, self.source, self.theorems, module)
        self.assertEqual(certificate["review"], "unreviewed_candidate")
        kernel.replay(kernel.Lean(LEAN), certificate, self.source, self.theorems, module)
        hand = kernel.hand_module(self.theorems)
        self.assertEqual(refusal(kernel.replay, kernel.Lean(LEAN), certificate, self.source, self.theorems, hand),
                         "module_differs_from_certificate")

    def test_supplied_step_for_a_solved_goal_is_refused(self):
        steps = dict(SUPPLIED, append_empty="simp [append_eq]")
        self.assertEqual(refusal(auto.search, kernel.Lean(LEAN), self.source, self.theorems, steps),
                         "supplied_step_not_requested")

    def test_circular_supplied_step_is_refused_before_its_kernel_run(self):
        steps = {"reverse_onto_eq": "simp [reverse_fast_eq]"}
        self.assertEqual(refusal(auto.search, kernel.Lean(LEAN), self.source, self.theorems, steps),
                         "circular_lemma")


class Mutants(unittest.TestCase):
    def test_wrong_implementations_never_certify_and_are_refuted(self):
        base, theorems = spxlist.check_fixture(), spxlist.load_statements()
        new = [t for t in theorems if not t["protected"]]
        for name in ("dropped_head", "duplicated_head", "wrong_order_length_preserving", "nil_drops_accumulator"):
            source = spxlist.mutant_source(name, base)
            lean = kernel.Lean(LEAN)
            self.assertEqual(refusal(kernel.prove, lean, source, theorems, kernel.hand_module(theorems)),
                             "build_error", name)
            verdicts = auto.triage(lean, spxlist.lean_definitions(spxlist.admitted(source)[0]), new)
            self.assertEqual(verdicts["reverse_onto_eq"]["verdict"], "refuted", name)
            self.assertEqual(verdicts["reverse_fast_spec"]["verdict"], "refuted", name)
            if name == "wrong_order_length_preserving":
                self.assertEqual(verdicts["reverse_fast_length"]["verdict"], "exhausted_search")


if __name__ == "__main__":
    unittest.main()
