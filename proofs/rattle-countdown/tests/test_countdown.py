"""Positive and negative gates for the rattle-countdown proof profile.

Integration cases need explicitly provisioned tools and are skipped otherwise:
  SEMAPRAX_COMPILER=<semaprax binary> and SEMAPRAX_Z3=<z3> or SEMAPRAX_LEAN=<lean 4.34.0>
Optional backend legs: SEMAPRAX_NATIVE=1 (host C toolchain), SEMAPRAX_NODE=<node>.
"""
from __future__ import annotations

import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))

import countdown  # noqa: E402
import model  # noqa: E402

COMPILER = os.environ.get("SEMAPRAX_COMPILER")
Z3, LEAN = os.environ.get("SEMAPRAX_Z3"), os.environ.get("SEMAPRAX_LEAN")
PROVER = ["--z3", Z3] if Z3 else ["--lean", LEAN] if LEAN else []
CASES = {
    "sum": ("sum.spx", "sum.json"),
    "branching": ("branching.spx", "branching.json"),
    "breaks": ("sum.spx", "sum_breaks_after_one.json"),
    "missing_decrement": ("missing_decrement.spx", "missing_decrement.json"),
    "one_arm": ("one_arm.spx", "one_arm.json"),
    "overflow": ("overflow.spx", "overflow.json"),
    "unsupported_call": ("unsupported_call.spx", "unsupported_call.json"),
}


def cli(*args: str) -> tuple[int, dict]:
    out = subprocess.run([sys.executable, str(ROOT / "countdown.py"), *args],
                         capture_output=True, text=True, check=False)
    try:
        return out.returncode, json.loads(out.stdout)
    except ValueError:
        raise AssertionError(f"exit {out.returncode}: {out.stdout}{out.stderr}") from None


def obligation(report: dict, name: str) -> dict:
    return next(o for o in report["obligations"] if o["name"] == name)


class OfflineGates(unittest.TestCase):
    """Refusals that fail closed before any tool is invoked."""

    def test_profile_terms_are_closed(self) -> None:
        names = {"n", "total", "start"}
        self.assertEqual(model.profile_term([">=", ["var", "n"], ["int", 0]], names, "bool"),
                         ("ge", ("var", "n"), ("int", 0)))
        for bad in (["pow", ["var", "n"], ["int", 2]], ["var", "hidden"], ["int", True],
                    ["int", "07"], ["+", ["var", "n"], ["int", 1]]):
            with self.assertRaises(model.ProfileError):
                model.profile_term(bad, names, "bool")

    def test_checked_arithmetic_mirror_truncates_and_refuses_overflow(self) -> None:
        self.assertEqual(model._checked("/", -7, 2, "x"), -3)
        self.assertEqual(model._checked("%", -7, 2, "x"), -1)
        for op, a, b in (("+", model.I64_MAX, 1), ("*", 1 << 62, 2), ("/", model.I64_MIN, -1),
                         ("%", 5, 0)):
            with self.assertRaises(model.LanguageFailure):
                model._checked(op, a, b, "x")

    def test_cost_model_and_invariant_drift_change_the_binding(self) -> None:
        profile = json.loads((ROOT / "profiles" / "sum.json").read_text())
        graph = {"revision": "r", "schema": "s"}
        before = countdown.binding(profile, b"src", graph)
        changed = dict(profile, invariant=profile["invariant"][:1])
        self.assertNotEqual(before["invariant_sha256"],
                            countdown.binding(changed, b"src", graph)["invariant_sha256"])
        saved = dict(model.COST_MODEL)
        try:
            model.COST_MODEL["while_condition_check"] = 2
            self.assertNotEqual(before["cost_model_sha256"],
                                countdown.binding(profile, b"src", graph)["cost_model_sha256"])
        finally:
            model.COST_MODEL.clear()
            model.COST_MODEL.update(saved)

    def test_unpinned_and_drifted_profiles_are_refused(self) -> None:
        source = str(ROOT / "fixtures" / "sum.spx")
        common = ["--source", source, "--compiler", sys.executable, "--z3", sys.executable]
        code, out = cli("check", "--profile", str(ROOT / "profiles" / "sum.json"), *common)
        self.assertEqual((code, out["refusal"]), (2, "profile_unpinned"))
        with tempfile.TemporaryDirectory() as tmp:
            pinned = json.loads((ROOT / "profiles" / "sum.json").read_text())
            pinned["source"] = {"sha256": "0" * 64, "graph_revision": "stale"}
            path = pathlib.Path(tmp, "pinned.json")
            path.write_text(json.dumps(pinned))
            code, out = cli("check", "--profile", str(path), *common)
            self.assertEqual((code, out["refusal"]), (2, "source_drift"))


@unittest.skipUnless(COMPILER and PROVER, "set SEMAPRAX_COMPILER and SEMAPRAX_Z3 or SEMAPRAX_LEAN")
class CompilerBoundGates(unittest.TestCase):
    tmp: pathlib.Path

    @classmethod
    def setUpClass(cls) -> None:
        cls.tmp = pathlib.Path(tempfile.mkdtemp(prefix="rattle-countdown-test-")).resolve()
        for name, (source, profile) in CASES.items():
            shutil.copyfile(ROOT / "fixtures" / source, cls.tmp / f"{name}.spx")
            code, out = cli("pin", "--profile", str(ROOT / "profiles" / profile),
                            "--source", str(cls.tmp / f"{name}.spx"), "--compiler", COMPILER,
                            "--out", str(cls.tmp / f"{name}.json"))
            assert code == 0, out

    @classmethod
    def tearDownClass(cls) -> None:
        shutil.rmtree(cls.tmp, ignore_errors=True)

    def args(self, name: str, *extra: str) -> list[str]:
        return ["--profile", str(self.tmp / f"{name}.json"), "--source", str(self.tmp / f"{name}.spx"),
                "--compiler", COMPILER, *PROVER, *extra]

    def check(self, name: str, *extra: str) -> tuple[int, dict]:
        return cli("check", *self.args(name, *extra))

    def assert_not_proved(self, report: dict, name: str) -> dict:
        ob = obligation(report, name)
        self.assertNotEqual(ob["status"], "proved", ob)
        if Z3:
            self.assertEqual(ob["status"], "refuted")
            self.assertIsNotNone(ob["first_failure"]["counterexample"])
        return ob

    def test_sum_zero_one_max_and_exact_fuel_boundary(self) -> None:
        code, report = self.check("sum")
        self.assertEqual(code, 0, report)
        self.assertTrue(all(o["status"] == "proved" for o in report["obligations"]))
        self.assertEqual(report["termination"]["max_iterations"], 1000)
        fuel = report["fuel"]
        self.assertTrue(fuel["static"]["fixed_cost"])
        self.assertEqual(fuel["verdict"], "sufficient_budget")
        boundary = fuel["exact_boundary"]
        self.assertTrue(boundary["confirmed"] and boundary["bound_is_exact"], boundary)
        self.assertEqual(boundary["at_steps"]["value"], "500500")
        self.assertEqual(boundary["at_steps_minus_one"]["kind"], "fuel_exhausted")
        self.assertEqual([(e["input"], e["iterations"]) for e in report["entries"]],
                         [(0, 0), (1, 1), (1000, 1000)])
        for entry in report["entries"]:
            self.assertEqual(entry["observed"]["steps_used"], entry["predicted"]["steps_used"])
            self.assertEqual(entry["predicted"]["steps_used"], entry["static_bound"])
        self.assertTrue(report["consistent"])

    def test_valid_computation_with_insufficient_fuel(self) -> None:
        _, report = self.check("sum")
        budget = report["fuel"]["exact_boundary"]["steps"] - 1
        code, report = self.check("sum", "--budget", str(budget))
        self.assertEqual(code, 0, report)
        self.assertEqual(report["fuel"]["verdict"], "observed_exhaustion")
        self.assertEqual(report["fuel"]["bound_status"], "proved")
        self.assertEqual(report["termination"]["verdict"], "proved")
        self.assertEqual(report["fuel"]["main"]["observed"]["steps_used"], budget)

    def test_branching_bound_covers_all_admitted_paths(self) -> None:
        code, report = self.check("branching")
        self.assertEqual(code, 0, report)
        fuel = report["fuel"]
        self.assertFalse(fuel["static"]["fixed_cost"])
        boundary = fuel["exact_boundary"]
        self.assertTrue(boundary["confirmed"])
        self.assertFalse(boundary["bound_is_exact"])
        self.assertLessEqual(boundary["steps"], fuel["main"]["static_bound"])
        self.assertEqual(boundary["at_steps"]["value"], "12")

    def test_missing_decrement_is_an_actual_non_progressing_loop(self) -> None:
        code, report = self.check("missing_decrement")
        self.assertEqual(code, 1, report)
        self.assert_not_proved(report, "strict_decrease")
        self.assertEqual(report["termination"]["verdict"], "non_progressing")
        self.assertEqual(report["exploration"]["witnesses"]["cycle"]["input"], 1)
        fuel = report["fuel"]
        self.assertEqual(fuel["verdict"], "observed_exhaustion")
        self.assertEqual(fuel["main"]["observed"]["steps_used"], countdown.CONTAINMENT_STEPS)
        self.assertEqual(report["differential"]["native"], "not_run_unproved")
        self.assertEqual(report["entries"], [])

    def test_decrement_on_one_arm_is_a_missing_proof(self) -> None:
        code, report = self.check("one_arm")
        self.assertEqual(code, 1, report)
        self.assert_not_proved(report, "strict_decrease")
        self.assertEqual(obligation(report, "preservation")["status"], "proved")
        self.assertEqual(report["termination"]["verdict"], "unproved_bound")
        witnesses = report["exploration"]["witnesses"]
        self.assertNotIn("cycle", witnesses)
        self.assertEqual((witnesses["rank_not_decreasing"]["input"],
                          witnesses["rank_not_decreasing"]["iteration"]), (2, 2))
        self.assertEqual(report["fuel"]["verdict"], "unproved_bound")
        self.assertEqual(report["fuel"]["main"]["observed"]["value"], "7")

    def test_overflowing_accumulator_fails_arithmetic_safety(self) -> None:
        code, report = self.check("overflow")
        self.assertEqual(code, 1, report)
        self.assert_not_proved(report, "arithmetic_safety")
        self.assertEqual(report["termination"]["max_iterations"], 64)
        failure = report["exploration"]["witnesses"]["language_failure"]
        self.assertEqual((failure["input"], failure["case"]), (63, "multiplication_overflow"))
        self.assertEqual(report["fuel"]["main"]["observed"]["kind"], "failed")
        self.assertEqual(report["differential"]["wasm"], "not_run_unproved")

    def test_invariant_true_initially_but_false_after_one_iteration(self) -> None:
        code, report = self.check("breaks")
        self.assertEqual(code, 1, report)
        self.assertEqual(obligation(report, "initialization")["status"], "proved")
        ob = self.assert_not_proved(report, "preservation")
        self.assertTrue(all("/total_zero/" in goal for goal in ob["failing_goals"]), ob)
        violated = report["exploration"]["witnesses"]["invariant_violated"]
        self.assertEqual((violated["input"], violated["iteration"], violated["conjunct"]),
                         (1, 1, "total_zero"))
        self.assertEqual(report["termination"]["verdict"], "unproved_bound")

    def test_call_in_loop_is_an_unsupported_profile(self) -> None:
        code, report = self.check("unsupported_call")
        self.assertEqual(code, 3, report)
        self.assertEqual(report["unsupported"]["reason"], "target_not_call_free")
        self.assertEqual(report["fuel"]["verdict"], "unsupported_profile")

    def test_source_invariant_and_cost_model_drift_invalidate_evidence(self) -> None:
        report_path = self.tmp / "sum.report.json"
        code, _ = self.check("sum", "--out", str(report_path))
        self.assertEqual(code, 0)
        code, out = cli("replay", *self.args("sum", "--report", str(report_path)))
        self.assertEqual((code, out), (0, {"replay": "replayed"}))

        drifted = self.tmp / "drifted.spx"
        drifted.write_bytes((self.tmp / "sum.spx").read_bytes().replace(b"1000)", b"999)"))
        code, out = cli("check", "--profile", str(self.tmp / "sum.json"), "--source", str(drifted),
                        "--compiler", COMPILER, *PROVER)
        self.assertEqual((code, out["refusal"]), (2, "source_drift"))
        code, out = cli("replay", "--profile", str(self.tmp / "sum.json"), "--source", str(drifted),
                        "--compiler", COMPILER, *PROVER, "--report", str(report_path))
        self.assertEqual((code, out["drift"]), (2, ["source_sha256"]))

        profile = json.loads((self.tmp / "sum.json").read_text())
        profile["invariant"] = profile["invariant"][:3]
        weakened = self.tmp / "weakened.json"
        weakened.write_text(json.dumps(profile))
        code, out = cli("replay", "--profile", str(weakened), "--source", str(self.tmp / "sum.spx"),
                        "--compiler", COMPILER, *PROVER, "--report", str(report_path))
        self.assertEqual((code, out["drift"]), (2, ["invariant_sha256", "profile_sha256"]))

        recorded = json.loads(report_path.read_text())
        recorded["binding"]["cost_model_sha256"] = "0" * 64
        older = self.tmp / "older-cost-model.json"
        older.write_bytes(countdown.canonical(recorded))
        code, out = cli("replay", *self.args("sum", "--report", str(older)))
        self.assertEqual((code, out["drift"]), (2, ["cost_model_sha256"]))

    @unittest.skipUnless(os.environ.get("SEMAPRAX_NATIVE") or os.environ.get("SEMAPRAX_NODE"),
                         "set SEMAPRAX_NATIVE=1 and/or SEMAPRAX_NODE=<node>")
    def test_terminating_cases_agree_across_interpreter_native_and_wasm(self) -> None:
        extra = (["--native"] if os.environ.get("SEMAPRAX_NATIVE") else []) + (
            ["--node", os.environ["SEMAPRAX_NODE"]] if os.environ.get("SEMAPRAX_NODE") else [])
        for name in ("sum", "branching"):
            code, report = self.check(name, *extra)
            self.assertEqual(code, 0, report)
            for leg in ("native", "wasm"):
                result = report["differential"][leg]
                if result != "not_requested":
                    self.assertTrue(result["agrees"], (name, leg, result))


    @unittest.skipUnless(os.environ.get("SEMAPRAX_NATIVE") and os.environ.get("SEMAPRAX_NODE"),
                         "both execution engines required")
    def test_endpoint_drivers_are_checked_before_backend_execution(self) -> None:
        for name, function, original in [("sum", "countdown_sum", 1000), ("branching", "countdown_even_sum", 7)]:
            for n in (0, 1, 1000):
                driver = f"driver_{name}_{n}"
                src = self.tmp / (driver + ".spx")
                text = (self.tmp / f"{name}.spx").read_text()
                src.write_text(text.replace(f"{function}({original})", f"{function}({n})"))
                code, pin = cli("pin", "--profile", str(ROOT / "profiles" / f"{name}.json"),
                                "--source", str(src), "--compiler", COMPILER,
                                "--out", str(self.tmp / f"{driver}.json"))
                self.assertEqual(code, 0, pin)
                code, report = self.check(driver, "--native", "--node", os.environ["SEMAPRAX_NODE"])
                self.assertEqual(code, 0, report)
                expected = sum(i for i in range(n + 1) if name == "sum" or i % 2 == 0)
                for leg in ("native", "wasm"):
                    self.assertEqual(report["differential"][leg]["stdout"], str(expected))


if __name__ == "__main__":
    unittest.main()
