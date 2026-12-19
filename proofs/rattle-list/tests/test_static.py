"""Static evidence that needs no external tool: source binding, profile, policy, parser."""
import pathlib
import sys
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))

import auto  # noqa: E402
import bench  # noqa: E402
import kernel  # noqa: E402
import spxlist  # noqa: E402
from spxlist import Refusal  # noqa: E402

FIXTURE = spxlist.FIXTURE.read_text("utf-8")


def refusal_code(fn, *args):
    try:
        fn(*args)
    except Refusal as refusal:
        return refusal.code
    return None


class SourceBinding(unittest.TestCase):
    def test_pins_present_and_current(self):
        spxlist.check_pins()

    def test_fixture_regenerates_byte_exactly_from_template(self):
        self.assertEqual(spxlist.check_fixture(), spxlist.generate_fixture())

    def test_reference_declarations_are_verbatim_law08_source(self):
        reference = spxlist.REFERENCE_FIXTURE.read_text("utf-8")
        self.assertIn(spxlist.declarations_slice(reference, '@id("list.append")'), FIXTURE)

    def test_reference_lean_definitions_equal_the_rust_exporter(self):
        defs, _ = spxlist.admitted(FIXTURE)
        spxlist.check_reference_binding(defs)

    def test_optimized_lean_definitions_are_structural(self):
        text = spxlist.lean_definitions(spxlist.admitted(FIXTURE)[0])
        self.assertIn("def reverse_onto (input acc : List Int) : List Int :=\n  match input with\n"
                      "  | [] => acc\n  | item :: rest => reverse_onto rest (item :: acc)\n"
                      "termination_by input.length\n", text)
        self.assertIn("def reverse_fast (input : List Int) : List Int :=\n  reverse_onto input []\n", text)

    def test_coverage_names_main_as_unsupported(self):
        _, coverage = spxlist.admitted(FIXTURE)
        self.assertIn({"stable_id": "app.main", "outcome": "unsupported_function"}, coverage)
        self.assertEqual([row["stable_id"] for row in coverage], sorted(row["stable_id"] for row in coverage))

    def test_protected_statements_are_bound_to_the_exporter(self):
        theorems = spxlist.load_statements()
        self.assertEqual(tuple(t["name"] for t in theorems[:5]), spxlist.PROTECTED_NAMES)
        drifted = [dict(t, rhs="input") if t["name"] == "reverse_eq" else t for t in theorems]
        self.assertEqual(refusal_code(spxlist.check_protected_statements, drifted), "protected_statement_drift")


class Admission(unittest.TestCase):
    def test_wrong_recursive_argument_is_refused_before_lean(self):
        source = spxlist.mutant_source("wrong_recursive_argument", FIXTURE)
        self.assertEqual(refusal_code(spxlist.admitted, source), "non_structural_recursion")

    def test_shape_preserving_mutants_are_admitted_but_compute_wrong_results(self):
        for name in ("dropped_head", "duplicated_head", "wrong_order_length_preserving", "nil_drops_accumulator"):
            defs, _ = spxlist.admitted(spxlist.mutant_source(name, FIXTURE))
            self.assertNotEqual(spxlist.Model(defs).run("reverse_fast", [1, 2, 3]), [3, 2, 1], name)

    def test_wrong_order_mutant_preserves_only_length(self):
        defs, _ = spxlist.admitted(spxlist.mutant_source("wrong_order_length_preserving", FIXTURE))
        result = spxlist.Model(defs).run("reverse_fast", [1, 2, 3])
        self.assertEqual((len(result), result), (3, [1, 2, 3]))

    def test_profile_refusals(self):
        cases = {
            "non_structural_recursion": ("reverse_onto(input, list_nil())", "reverse_fast(input)"),
            "declaration_inventory": ('@id("list.reverse_fast")', '@id("list.reverse_quick")'),
            "unknown_callee": ("reverse_onto(input, list_nil())", "reverse_ontoo(input, list_nil())"),
            "signature_outside_profile": ("fn reverse_fast(input: List<i64>) -> List<i64> {",
                                          "fn reverse_fast(input: List<i64>) -> List<i64>\n    requires true\n{"),
            "identity_name_mismatch": ("fn reverse_fast(", "fn reverse_quick("),
        }
        for code, (old, new) in cases.items():
            self.assertEqual(FIXTURE.count(old), 1, code)
            self.assertEqual(refusal_code(spxlist.admitted, FIXTURE.replace(old, new)), code, code)


class ModelCounts(unittest.TestCase):
    def setUp(self):
        self.model = spxlist.Model(spxlist.admitted(FIXTURE)[0])

    def test_logical_construction_is_linear_for_fast_and_quadratic_for_reference(self):
        for n in range(41):
            values = list(range(n))
            self.assertEqual(self.model.run("reverse_fast", values), values[::-1])
            self.assertEqual((self.model.cons, self.model.uncons), (n, n + 1))
            self.assertEqual(self.model.run("reverse", values), values[::-1])
            tri = n * (n + 1) // 2
            self.assertEqual((self.model.cons, self.model.uncons), (tri, tri + n + 1))

    def test_helper_returns_reference_reverse_followed_by_accumulator(self):
        for xs, acc in (([], []), ([1], [9]), ([1, 2, 3], [7, 7]), ([5, -5, 5], [])):
            self.assertEqual(self.model.run("reverse_onto", xs, acc),
                             self.model.run("reverse", xs) + acc)

    def test_spine_bound_is_enforced_by_the_model(self):
        self.assertEqual(len(self.model.run("reverse_fast", list(range(8192)))), 8192)
        self.assertEqual(refusal_code(self.model.run, "reverse_fast", list(range(8193))), "list_length_limit")


class Policy(unittest.TestCase):
    NAMES = [t["name"] for t in spxlist.load_statements()]

    def check(self, body, goal="reverse_onto_eq"):
        preds = self.NAMES[:self.NAMES.index(goal)]
        return refusal_code(kernel.admissible_tactic, body, goal, preds, self.NAMES)

    def test_hand_and_protected_tactics_are_admissible(self):
        module = kernel.hand_module(spxlist.load_statements())
        for index, name in enumerate(self.NAMES):
            self.assertIsNone(kernel.admissible_tactic(module["tactics"][name], name, self.NAMES[:index], self.NAMES))

    def test_refused_bodies(self):
        for body in ("sorry", "exact sorry", "admit", "#print axioms append_eq", "set_option maxHeartbeats 0 in simp",
                     "native_decide", "simp\tonly", "simp [r\u00e9verse]", "", "x" * 4097,
                     "simp [unknown]", "simp\nrun_tac pure ()", "simp; done", "axiom bad : False", "import Mathlib"):
            self.assertEqual(self.check(body), "tactic_policy", body)

    def test_forward_and_self_citations_are_circular(self):
        self.assertEqual(self.check("simp [reverse_fast_eq]"), "circular_lemma")
        self.assertEqual(self.check("exact reverse_onto_eq input acc"), "circular_lemma")
        self.assertEqual(self.check("simp [SemapraxRattleList.reverse_fast_spec]"), "circular_lemma")
        self.assertIsNone(self.check("simp [reverse_eq]"))

    def test_routine_grammar_has_no_generalization_step(self):
        theorems = spxlist.load_statements()
        defs, _ = spxlist.admitted(FIXTURE)
        onto = next(t for t in theorems if t["name"] == "reverse_onto_eq")
        cands = auto.candidates(onto, defs, self.NAMES[:5])
        self.assertEqual(cands, auto.candidates(onto, defs, self.NAMES[:5]))
        self.assertTrue(all("generalizing" not in tactic for _, tactic in cands))
        self.assertLessEqual(len(cands), auto.MAX_CANDIDATES)


class KernelReport(unittest.TestCase):
    NAMES = ["SemapraxRattleList.a", "SemapraxRattleList.b"]

    def parse(self, output, returncode=0, timed_out=False):
        run = kernel.KernelRun(returncode, output, timed_out, 0.0)
        return refusal_code(kernel.parse_report, self.NAMES, run)

    def test_accepts_standard_axioms_only(self):
        ok = "'SemapraxRattleList.a' depends on axioms: [propext, Quot.sound]\n" \
             "'SemapraxRattleList.b' does not depend on any axioms\n"
        self.assertIsNone(self.parse(ok))
        run = kernel.KernelRun(0, ok, False, 0.0)
        self.assertEqual(kernel.parse_report(self.NAMES, run),
                         [["SemapraxRattleList.a", ["Quot.sound", "propext"]], ["SemapraxRattleList.b", []]])

    def test_refusals(self):
        a = "'SemapraxRattleList.a' depends on axioms: [propext]\n"
        b = "'SemapraxRattleList.b' does not depend on any axioms\n"
        self.assertEqual(self.parse(a), "missing_theorem")
        self.assertEqual(self.parse(a + a + b), "duplicate_theorem")
        self.assertEqual(self.parse(a + "'SemapraxRattleList.b' depends on axioms: [sorryAx]\n"), "admitted_hole")
        self.assertEqual(self.parse(a + "'SemapraxRattleList.b' depends on axioms: [Lean.ofReduceBool]\n"),
                         "forbidden_axiom")
        self.assertEqual(self.parse("Doc.lean:3:0: error: unknown identifier\n" + a + b), "build_error")
        self.assertEqual(self.parse("Doc.lean:3:0: error(lean.unknownIdentifier): x\n" + a + b), "build_error")
        self.assertEqual(self.parse("Doc.lean:9:8: warning: declaration uses `sorry`\n" + a + b), "admitted_hole")
        self.assertEqual(self.parse(a + b, timed_out=True), "timeout")
        self.assertEqual(self.parse(a + b, returncode=1), "kernel_nonzero_exit")
        self.assertEqual(self.parse("nothing\n"), "unrecognized_output")


class CertificateBinding(unittest.TestCase):
    def setUp(self):
        self.theorems = spxlist.load_statements()
        self.module = kernel.hand_module(self.theorems)
        self.cert = {**kernel.prepare(FIXTURE, self.theorems, self.module), "axioms": []}

    def code(self, cert, source=FIXTURE, theorems=None, module=None):
        return refusal_code(kernel.verify_before_kernel, cert, source, theorems or self.theorems, module)

    def test_unchanged_binding_passes_pre_kernel(self):
        self.assertIsNone(self.code(self.cert, module=self.module))
        self.assertEqual(kernel.prepare(FIXTURE, self.theorems, self.module),
                         kernel.prepare(FIXTURE, self.theorems, self.module))

    def test_changed_theorem_statement_is_refused(self):
        changed = [dict(t, rhs="input") if t["name"] == "reverse_fast_eq" else t for t in self.theorems]
        self.assertEqual(self.code(self.cert, theorems=changed), "certificate_drift")

    def test_changed_law_association_is_refused(self):
        cert = dict(self.cert, theorem_law_ids=[[n, "list.reverse"] for n, _ in self.cert["theorem_law_ids"]])
        self.assertEqual(self.code(cert), "certificate_drift")

    def test_changed_source_is_refused(self):
        source = spxlist.mutant_source("dropped_head", FIXTURE)
        self.assertEqual(self.code(self.cert, source=source), "certificate_drift")

    def test_tampered_module_and_other_module_are_refused(self):
        tactics = dict(self.module["tactics"], reverse_fast_length="simp [reverse_fast_eq, reverse_length]")
        other = kernel.build_module("hand", tactics, self.module["provenance"])
        self.assertEqual(self.code(dict(self.cert, proof_module=other)), "certificate_drift")
        self.assertEqual(self.code(self.cert, module=other), "module_differs_from_certificate")


class BenchGeneration(unittest.TestCase):
    LIB = bench.library(FIXTURE)

    def test_programs_are_admitted_and_bounded(self):
        for n in (0, 1, 32, 33, 97):
            values = bench.distribution("extreme", n)
            for impl in bench.IMPLEMENTATIONS:
                text = bench.program(self.LIB, impl, values, 32)
                defs, coverage = spxlist.admitted(text)
                self.assertIn({"stable_id": "bench.fingerprint", "outcome": "unsupported_function"}, coverage)
                self.assertTrue(all(line.count("list_cons(") <= 32 for line in text.splitlines()))
        text = bench.program(self.LIB, "fast", [], 32)
        self.assertIn("    fingerprint(reverse_fast(list_nil()), 0)\n}\n", text)
        text = bench.program(self.LIB, "reference", list(range(33)), 32)
        self.assertIn("    let s0 = cat(c0, c1);\n    fingerprint(reverse(s0), 0)\n", text)

    def test_literals_and_oracle(self):
        self.assertEqual(bench.literal(bench.I64_MIN), "-9223372036854775807 - 1")
        self.assertEqual(refusal_code(bench.literal, bench.I64_MAX + 1), "element_out_of_i64")
        self.assertEqual((bench.trunc_rem(-7, 3), bench.trunc_rem(7, -3)), (-1, 1))
        self.assertEqual((bench.fingerprint([]), bench.fingerprint([1])), (0, 8))
        values = bench.distribution("lcg", 50, 1017)
        self.assertEqual(values, bench.distribution("lcg", 50, 1017))
        self.assertTrue(all(bench.I64_MIN <= v <= bench.I64_MAX for v in values))
        self.assertNotEqual(bench.oracle("fast", [1, 2]), bench.oracle("control", [1, 2]))

    def test_fingerprint_separates_mutant_outputs(self):
        for name in ("dropped_head", "duplicated_head", "wrong_order_length_preserving", "nil_drops_accumulator"):
            model = spxlist.Model(spxlist.admitted(spxlist.mutant_source(name, FIXTURE))[0])
            for dist, size in (("ramp", 17), ("extreme", 5)):
                values = bench.distribution(dist, size)
                self.assertNotEqual(bench.fingerprint(model.run("reverse_fast", values)),
                                    bench.oracle("fast", values), name)


if __name__ == "__main__":
    unittest.main()
