"""Foreign-path review over real compiler Graph JSON and the LAW-09 pack inputs."""
from __future__ import annotations

import json
import shutil
import unittest

from boundary_review import foreign_path as fp
from boundary_review.core import ReviewRefusal
from boundary_review.observe import judge_provider, observe_provider

from ._support import FIXTURES, LAW09_PACK, TempTree, compiler, rustc

WRAPPER, FORWARDER, IMPORT = "interop.public_add", "interop.add", "host.add"
BEHAVIOR = [f"law09.add.behavior:{c}" for c in fp.CATEGORIES]
RANGE = "law09.add.behavior:return_i64_range"


def saturating_add(left: int, right: int) -> int:
    return max(-2**63, min(2**63 - 1, left + right))


def request(tree: TempTree, **overrides) -> dict:
    base = {"source": str(tree.root / "forwarder.spx"), "wrapper": WRAPPER,
            "forwarder": FORWARDER, "import": IMPORT, "rust_path": "fixture_math::add",
            "assumptions": str(LAW09_PACK / "assumptions.json"),
            "binding": str(tree.root / "binding.json"),
            "law09_report": str(LAW09_PACK / "report-expectations.json")}
    base.update(overrides)
    return base


def own_assumptions(tree: TempTree, **changes) -> str:
    doc = json.loads((LAW09_PACK / "assumptions.json").read_text(encoding="utf-8"))
    for key, value in changes.items():
        if value is None:
            doc.pop(key)
        else:
            doc[key] = value
    return str(tree.write_json("assumptions.json", doc))


def refusal(call) -> str:
    try:
        call()
    except ReviewRefusal as exc:
        return exc.code
    raise AssertionError("expected a refusal")


class RouteDerivation(unittest.TestCase):
    def test_two_hop_route_and_conditions_from_linked_graph(self) -> None:
        with TempTree("foreign") as tree:
            view = fp.review(compiler(), request(tree))
            again = fp.review(compiler(), request(tree))
        self.assertEqual(view, again, "the view is deterministic")
        self.assertEqual(view["inputs"]["graph"]["schema"], "semaprax.graph.v52")
        route = view["route"]
        self.assertEqual(route["shortest_path"], [WRAPPER, FORWARDER, IMPORT])
        self.assertEqual([h["forwarded_parameters"] for h in route["hops"]],
                         [["left", "right"], ["left", "right"]])
        self.assertEqual(route["import"]["failure_domain"], "host.math.v1")
        self.assertEqual(route["import"]["effects"], ["host.math"])
        self.assertEqual(view["classes"]["declared"], sorted(BEHAVIOR + [RANGE]))
        self.assertEqual(view["classes"]["unknown"], [])
        self.assertEqual(view["classes"]["checked_at_runtime"], [])
        self.assertEqual(len(view["classes"]["independently_proved"]), 4)
        for entry in route["reliance"]:
            self.assertEqual(entry["relied_on_by"], [
                {"caller": WRAPPER, "via": [WRAPPER, FORWARDER, IMPORT]},
                {"caller": FORWARDER, "via": [FORWARDER, IMPORT]}])
        self.assertEqual(view["guard"]["range"], [0, 50])
        self.assertEqual(view["guard"]["does_not_check"], list(fp.CATEGORIES))
        self.assertTrue(view["law09_report"]["consistent_with_derivation"])
        self.assertEqual(view["law09_report"]["trust"], "untrusted_projection")

    def test_existing_direct_route_is_preserved(self) -> None:
        with TempTree("foreign") as tree:
            tree.edit("forwarder.spx", "    add(left, right)\n", "    host_add(left, right)\n")
            view = fp.review(compiler(), request(tree, forwarder=None))
        self.assertEqual(view["route"]["shortest_path"], [WRAPPER, IMPORT])
        self.assertEqual(len(view["route"]["hops"]), 1)

    def test_unsupported_shapes_and_wrong_links_refuse(self) -> None:
        cases = {
            "parameter_order_changed": ("    add(left, right)\n", "    add(right, left)\n"),
            "unsupported_branch": ("    add(left, right)\n",
                                   "    if left > 0 { add(left, right) } else { 0 }\n"),
            "unsupported_statement": ("    add(left, right)\n",
                                      "    let first = left;\n    add(first, right)\n"),
            "wrong_link": ("    add(left, right)\n", "    host_add(left, right)\n"),
        }
        for code, (old, new) in cases.items():
            with self.subTest(code), TempTree("foreign") as tree:
                tree.edit("forwarder.spx", old, new)
                self.assertEqual(refusal(lambda: fp.review(compiler(), request(tree))), code)
        with TempTree("foreign") as tree:
            self.assertEqual(refusal(lambda: fp.review(
                compiler(), request(tree, rust_path="fixture_math::sub"))), "wrong_symbol")
            self.assertEqual(refusal(lambda: fp.review(
                compiler(), request(tree, forwarder="interop.absent"))), "wrong_link")
            self.assertEqual(refusal(lambda: fp.review(
                compiler(), request(tree, wrapper="interop.absent"))), "missing_link")
        with TempTree("foreign") as tree:
            tree.edit("forwarder.spx", "    host_add(left, right)\n", "    public_add(left, right)\n")
            # Either the compiler or the review must refuse the cycle; neither may pass it.
            self.assertIn(refusal(lambda: fp.review(compiler(), request(tree))),
                          {"call_cycle", "compiler_refused_graph"})

    def test_conditional_result_does_not_reach_wasm_or_native_builds(self) -> None:
        with TempTree("foreign") as tree:
            for target in ("wasm", "native"):
                admission = compiler().admission(tree.root / "forwarder.spx", target)
                self.assertEqual(admission["status"], "refused", target)
                self.assertTrue(str(admission["code"]).startswith("SPX-"), admission)


class Invalidation(unittest.TestCase):
    """Each independent mutation changes exactly the relevant part of the review."""

    def baseline(self, tree: TempTree) -> tuple[dict, dict]:
        req = request(tree, assumptions=own_assumptions(tree))
        return req, fp.review(compiler(), req)

    def assert_exactly(self, tree, req, old, expected) -> dict:
        new = fp.review(compiler(), req)
        self.assertEqual(fp.changed_sections(old, new), expected)
        self.assertEqual(refusal(lambda: fp.verify_current(compiler(), req, old)), "stale_review")
        return new

    def test_feature_change(self) -> None:
        with TempTree("foreign") as tree:
            req, old = self.baseline(tree)
            binding = json.loads((tree.root / "binding.json").read_text(encoding="utf-8"))
            binding["features"] = ["checked"]
            tree.write_json("binding.json", binding)
            self.assert_exactly(tree, req, old, ["features"])

    def test_rust_implementation_change(self) -> None:
        with TempTree("foreign") as tree:
            req, old = self.baseline(tree)
            shutil.copy(tree.root / "rust" / "wrong_in_range.rs", tree.root / "rust" / "honest.rs")
            self.assert_exactly(tree, req, old, ["provider_source"])

    def test_adapter_byte_change(self) -> None:
        with TempTree("foreign") as tree:
            req, old = self.baseline(tree)
            tree.edit("adapter/host_add_guard.rs", "40909", "40910")
            self.assert_exactly(tree, req, old, ["adapter"])

    def test_wrapper_edge_change(self) -> None:
        with TempTree("foreign") as tree:
            req, old = self.baseline(tree)
            tree.edit("forwarder.spx", "    add(left, right)\n", "    host_add(left, right)\n")
            self.assertEqual(refusal(lambda: fp.verify_current(compiler(), req, old)), "wrong_link")
            req["forwarder"] = None
            new = self.assert_exactly(tree, req, old, ["graph", "route", "source"])
            diff = fp.diff_assumptions(old, new)
            self.assertTrue(diff["route_changed"])
            self.assertFalse(diff["requires_review"], "conditions are unchanged")

    def test_accepted_assumption_meaning_change(self) -> None:
        with TempTree("foreign") as tree:
            req, old = self.baseline(tree)
            own_assumptions(tree, return_i64_range=[0, 60])
            new = self.assert_exactly(tree, req, old, ["assumptions", "conditions", "guard"])
            diff = fp.diff_assumptions(old, new)
            self.assertEqual([c["id"] for c in diff["changed"]], [RANGE])
            self.assertEqual(diff["added"], [])
            self.assertFalse(diff["public_signature_changed"])
            self.assertTrue(diff["requires_review"])

    def test_added_assumption_is_visible_with_unchanged_signature(self) -> None:
        with TempTree("foreign") as tree:
            base = fp.review(compiler(), request(
                tree, assumptions=own_assumptions(tree, return_i64_range=None)))
            shutil.copy(LAW09_PACK / "assumptions.json", tree.root / "assumptions.json")
            candidate = fp.review(compiler(), request(
                tree, assumptions=str(tree.root / "assumptions.json")))
        diff = fp.diff_assumptions(base, candidate)
        self.assertEqual(diff["added"], [RANGE])
        self.assertFalse(diff["public_signature_changed"])
        self.assertFalse(diff["route_changed"])
        self.assertTrue(diff["requires_review"])

    def test_stale_artifact_and_forged_view_refuse(self) -> None:
        with TempTree("foreign") as tree:
            req, old = self.baseline(tree)
            self.assertEqual(fp.verify_current(compiler(), req, old)["digest"], old["digest"])
            forged = json.loads(json.dumps(old))
            forged["classes"]["independently_proved"].append(BEHAVIOR[0])
            self.assertEqual(refusal(lambda: fp.verify_current(compiler(), req, forged)),
                             "view_digest_mismatch")
            (tree.root / "Cargo.lock").write_text("version = 4\n", encoding="utf-8")
            self.assertEqual(refusal(lambda: fp.verify_current(compiler(), req, old)), "stale_review")


class Policy(unittest.TestCase):
    def test_strict_and_theorem_policies_stay_closed_even_with_forged_report(self) -> None:
        with TempTree("foreign") as tree:
            forged = tree.write_json("forged-report.json", {
                "accepted": True, "foreign_internals_proved": True,
                "runtime_call_observed": True, "accepted_conditions": BEHAVIOR})
            view = fp.review(compiler(), request(tree, law09_report=str(forged)))
        self.assertFalse(view["law09_report"]["consistent_with_derivation"])
        self.assertIn("claims_foreign_internals_proved", view["law09_report"]["mismatches"])
        self.assertEqual(view["classes"]["independently_proved"],
                         sorted(f["fact"] for f in view["route"]["source_facts"]))
        target = view["inputs"]["target"]
        for kind in ("strict", "theorem_required"):
            self.assertEqual(refusal(lambda: fp.evaluate_policy(view, {"kind": kind, "target": target})),
                             f"{kind}_refuses_conditional_evidence")

    def test_conditional_policy_is_exact_and_non_transferable(self) -> None:
        with TempTree("foreign") as tree:
            view = fp.review(compiler(), request(tree))
            unknown = fp.review(compiler(), request(
                tree, assumptions=own_assumptions(tree, assumes_no_panics=False)))
        target = view["inputs"]["target"]
        policy = {"kind": "conditional", "target": target, "view_digest": view["digest"],
                  "accepted_conditions": BEHAVIOR + [RANGE]}
        result = fp.evaluate_policy(view, policy)
        self.assertEqual(result["grants"], [])
        self.assertFalse(result["foreign_internals_proved"])
        self.assertEqual(refusal(lambda: fp.evaluate_policy(view, {**policy, "target": "wasm32"})),
                         "conditional_not_transferable")
        self.assertEqual(refusal(lambda: fp.evaluate_policy(
            view, {**policy, "accepted_conditions": BEHAVIOR})), "condition_not_accepted")
        self.assertEqual(refusal(lambda: fp.evaluate_policy(
            view, {**policy, "view_digest": unknown["digest"]})), "policy_view_mismatch")
        self.assertEqual(refusal(lambda: fp.evaluate_policy(
            unknown, {**policy, "view_digest": unknown["digest"]})),
            "unknown_condition_not_acceptable")


class Providers(unittest.TestCase):
    """Honest, out-of-range and in-range-but-wrong Rust bodies against one law."""

    def judge(self, provider_path) -> dict:
        with TempTree("foreign") as tree:
            shutil.copy(provider_path, tree.root / "rust" / "honest.rs")
            view = fp.review(compiler(), request(tree))
            observation = observe_provider(rustc(), tree.root / "rust" / "honest.rs", 20, 22)
            return judge_provider(view, observation, saturating_add)

    def test_guard_range_and_independent_oracle_are_separate(self) -> None:
        honest = self.judge(FIXTURES / "foreign" / "rust" / "honest.rs")
        self.assertEqual((honest["value"], honest["within_declared_range"],
                          honest["oracle_agrees"]), (42, True, True))
        out_of_range = self.judge(LAW09_PACK / "rust" / "bad-return.rs")
        self.assertEqual(out_of_range["value"], 1042)
        self.assertFalse(out_of_range["within_declared_range"])
        self.assertEqual(out_of_range["expected_guard_outcome"], "refuse_import_status_40909")
        self.assertFalse(out_of_range["guard_outcome_observed"])
        for wrong in (FIXTURES / "foreign" / "rust" / "wrong_in_range.rs",
                      LAW09_PACK / "rust" / "weak-law.rs"):
            judged = self.judge(wrong)
            self.assertTrue(judged["within_declared_range"], wrong.name)
            self.assertFalse(judged["oracle_agrees"], f"oracle must catch {wrong.name}")

    def test_observation_of_another_provider_is_stale(self) -> None:
        with TempTree("foreign") as tree:
            view = fp.review(compiler(), request(tree))
            observation = observe_provider(rustc(), tree.root / "rust" / "wrong_in_range.rs", 20, 22)
        self.assertEqual(refusal(lambda: judge_provider(view, observation, saturating_add)),
                         "stale_provider_observation")


class CommandLine(unittest.TestCase):
    def test_committed_request_fixture_runs_through_the_cli(self) -> None:
        import contextlib
        import io

        from boundary_review.__main__ import main
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = main(["--compiler", str(compiler().binary), "foreign",
                         "--request", str(FIXTURES / "foreign" / "request.json")])
        self.assertEqual(code, 0)
        view = json.loads(out.getvalue())["view"]
        self.assertEqual(view["route"]["shortest_path"], [WRAPPER, FORWARDER, IMPORT])
        self.assertTrue(view["law09_report"]["consistent_with_derivation"])


if __name__ == "__main__":
    unittest.main()
