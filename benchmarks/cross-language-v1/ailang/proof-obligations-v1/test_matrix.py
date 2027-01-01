"""Offline controls for the matrix and AILANG replay; no toolchain is invoked."""
import importlib.util
import json
from pathlib import Path
import sys
import tempfile
import unittest

path = Path(__file__).with_name("matrix.py")
spec = importlib.util.spec_from_file_location("obligation_matrix", path)
matrix = importlib.util.module_from_spec(spec)
spec.loader.exec_module(matrix)
compare, witness = matrix.compare, matrix.witness
SQUARE = compare.sources()
CASES = {c.name: c for c in matrix.matrix_cases.build(compare.AILANG, compare.VERIFY.parent, SQUARE)}
AT = Path("/private/tmp/unique/square.ail")


def run(stdout=b"", code=0, stderr=b""):
    return {"exit": code, "stdout": stdout, "stderr": stderr, "wall_ns": 1,
            "sampled_tree_peak_kib": None, "leader_wait4_peak_kib": 1}


def ail_report(rows, code=0, **changes):
    report = {"numeric_model": {"int_overflow": "checked"}, "results": rows,
              "inconclusive": 0, "skipped": 0, "errors": 0}
    for status in ("verified", "counterexample"):
        report[status] = sum(r["status"] == status for r in rows)
    report["outcome"] = "counterexample" if report["counterexample"] else "verified"
    return run(json.dumps(report | changes).encode(), code)


def verified(*names):
    return [{"function": name, "status": "verified"} for name in names]


def spx_report(case, rows, status, code, scope=None, templates=()):
    analysis = {"functions": rows, "templates": list(templates)}
    if scope:
        analysis["scope"] = scope
    return run(json.dumps({"authority": "none", "source": compare.session.digest(case.spx), "compiler": "hash",
                           "status": status, "tools": {}, "analysis": analysis}).encode(), code)


def violation(clause="(result > 0)", name="bounded", file="square.ail"):
    return run(b"", 1, f"Error: execution failed: contract violation: ensures failed in {name} at {file}:5:13: {clause}\n".encode())


class StrictDiagnostics(unittest.TestCase):
    def test_strict_negative_summary_cannot_mask_proofs_or_other_errors(self):
        case = CASES["recursion.true"]
        record = ail_report([{"function": "down", "status": "inconclusive"}], 1,
                            outcome="inconclusive", inconclusive=1)
        message = b"1 contract(s) inconclusive (not proved; fails this run): down (exhausted)\n"
        def category(data):
            return matrix.ail_rows(case, data, AT, AT.parent)[0]["down"]["category"]
        self.assertEqual(category(record | {"stderr": message}), "unknown")
        self.assertEqual(category(record | {"stderr": message + b"bad\n"}), "tool_error")
        self.assertEqual(category(ail_report(verified("down")) | {"stderr": message}), "tool_error")

    def test_runtime_failure_redacts_scratch(self):
        error = f"Error: execution failed: RT001: integer division by zero at {AT}:1:1\n"
        result = witness.outcome(run(b"", 1, error.encode()), AT)
        self.assertIn("$SCRATCH", result["reason"])
        self.assertNotIn(str(AT.parent), result["reason"])


class Sources(unittest.TestCase):
    def test_every_required_category_has_true_false_and_weak_pairs(self):
        for category in ("records", "variants", "utf8", "nested_calls", "recursion", "collections", "generics",
                         "overflow", "failure_path", "application_calendar", "application_checkout"):
            kinds = {c.kind for c in CASES.values() if c.category == category}
            self.assertEqual(kinds, {"true", "false", "weak"}, category)
        for case in CASES.values():
            self.assertEqual(case.spx.count(matrix.matrix_cases.MAIN), 1)
            self.assertEqual(case.kind == "false", False in case.truth.values(), case.name)
            for identity, name in case.targets.items():
                self.assertEqual(case.spx.count(f'@id("{identity}")'.encode()), 1)
                self.assertEqual(case.ail.count(f"func {name}".encode()), 1)


class Coverage(unittest.TestCase):
    case = CASES["application_checkout.true"]

    def ail(self, observation, **options):
        target = Path("/private/tmp/unique/checkout.ail")
        return matrix.ail_rows(self.case, observation, target, Path("/private/tmp/unique"), **options)[0]

    def test_missing_or_open_helper_blocks_the_callers_claim(self):
        rows = self.ail(ail_report(verified("adult", "discounted", "checkout_flags")))
        self.assertEqual(matrix.claim(rows), "all_targets_proved")
        partial = ail_report(verified("adult", "checkout_flags"))
        for options in ({}, {"uncontracted": ("discounted",)}):
            rows = self.ail(partial, **options)
            self.assertEqual(rows["checkout_flags"]["category"], "assumed_helper")
            self.assertEqual(matrix.claim(rows), "no_full_proof")

    def test_partial_or_inconsistent_ailang_reports_are_refused(self):
        rows = verified("adult", "discounted", "checkout_flags")
        for report in (ail_report(rows, verified=2), ail_report(rows, skipped=1), ail_report(rows, code=1),
                       ail_report(rows, numeric_model={"int_overflow": "reported"}), ail_report(verified("other"))):
            with self.assertRaises(ValueError):
                self.ail(report)

    def test_semaprax_cannot_hide_an_unproved_target(self):
        def rows(last):
            return [{"id": key, "status": "proved"} for key in ("checkout.adult", "checkout.discounted", "app.main")] + last
        flags = [{"id": "checkout.flags", "status": "proved"}]
        good = spx_report(self.case, rows(flags), "proved", 0)
        result = matrix.spx_rows(self.case, good, self.case.spx, "hash", "/x")
        self.assertEqual(matrix.claim(result), "all_targets_proved")
        for bad in (rows([]), rows([{"id": "checkout.flags", "status": "incomplete"}])):
            with self.assertRaises(ValueError):
                matrix.spx_rows(self.case, spx_report(self.case, bad, "proved", 0), self.case.spx, "hash", "/x")
        with self.assertRaises(ValueError):
            matrix.spx_rows(self.case, good, self.case.spx + b"\n", "hash", "/x")

    def test_unreplayed_semaprax_refutation_stays_separate(self):
        case = CASES["records.false"]
        status = {"domain_id": "semaprax.contract.v1", "code": 2}
        for mode, want in (("interpreter_trace", "refuted_replayed"), ("checked_graph_only", "refuted_unreplayed")):
            rows = [{"id": "square.bounded", "status": "refuted",
                     "witness": {"replay": {"mode": mode, "trace": "t", "status": status}}}]
            report = spx_report(case, rows, "refuted", 3, {"excluded": ["app.main"]})
            result = matrix.spx_rows(case, report, case.spx, "hash", "/x")
            self.assertEqual(result["bounded"]["category"], want)

    def test_every_refuted_instance_needs_its_own_replay(self):
        case = CASES["records.false"]
        status = {"domain_id": "semaprax.contract.v1", "code": 2}
        rows = [{"status": "refuted", "replay": {"mode": "interpreter_trace", "trace": "t", "status": status}},
                {"status": "refuted"}]
        self.assertEqual(matrix.spx_category(case, rows, None)["category"], "refuted_unreplayed")

    def test_single_runtime_probe_cannot_cover_other_targets(self):
        rows = {name: {"category": "unsupported"} for name in ("adult", "checkout_flags")}
        matrix.Runner.mark(rows, True, "checkout_flags(18, 100)")
        self.assertEqual(rows["adult"]["category"], "unsupported")
        self.assertEqual(rows["checkout_flags"]["category"], "runtime_only")

    def test_timeout_unknown_and_unsupported_are_distinct(self):
        late = {"category": "incomplete", "reason": "verification timed out"}
        self.assertEqual(self.ail(late)["adult"]["category"], "timeout")
        case = CASES["recursion.true"]
        for row, want in (({"status": "inconclusive", "reason_code": "bounded_unrolling_inconclusive"}, "unknown"),
                          ({"status": "skipped"}, "unsupported"), ({"status": "verified"}, "bounded_proof")):
            report = ail_report([{"function": "down", **row}], outcome="verified" if want == "bounded_proof" else "open")
            result = matrix.ail_rows(case, report, Path("/tmp/countdown.ail"), "/tmp")[0]
            self.assertEqual(result["down"]["category"], want)

    def test_contradicted_semantics_are_reported(self):
        false = CASES["records.false"]
        self.assertTrue(matrix.contradictions(false, {"bounded": {"category": "static_proof"}}))
        self.assertFalse(matrix.contradictions(false, {"bounded": {"category": "unknown"}}))
        self.assertTrue(matrix.contradictions(CASES["records.true"], {"bounded": {"category": "refuted_replayed"}}))


class Replay(unittest.TestCase):
    def square(self, replies, model=None):
        calls = []
        with tempfile.TemporaryDirectory() as root:
            def execute(target, checked):
                calls.append((target.read_bytes(), checked))
                return replies[len(calls) - 1]
            result = witness.replay_square(execute, SQUARE["false"][1], SQUARE["exact"][1],
                                           {"model": model}, Path(root) / "square.ail")
        return result, calls

    def test_square_replays_zero_with_all_controls(self):
        result, calls = self.square([violation(), run(b"0\n"), run(b"1\n"), run(b"0\n")])
        self.assertEqual(result["status"], "confirmed")
        self.assertEqual([checked for _, checked in calls], [True, False, True, True])
        self.assertIn(b"bounded({count: 0})", calls[0][0])
        self.assertIn(b"ensures { result > 0 }", calls[0][0])

    def test_square_rejects_wrong_failures_and_controls(self):
        good = [violation(), run(b"0\n"), run(b"1\n"), run(b"0\n")]
        for index, reply, want in (
                (0, run(b"0\n"), "disagreement"), (0, violation("(result >= 0)"), "inconclusive"),
                (0, violation(name="other"), "inconclusive"), (0, violation(file="other.ail"), "inconclusive"),
                (0, run(b"", 1, b"Error: parse failure\n"), "inconclusive"),
                (1, violation(), "inconclusive"), (2, violation(), "inconclusive"), (3, violation(), "inconclusive")):
            replies = list(good)
            replies[index] = reply
            self.assertEqual(self.square(replies)[0]["status"], want)
        other = [{"name": "d", "sort": "Input", "value": "(mk-Input 7)"}]
        self.assertEqual(self.square(good, other)[0]["status"], "disagreement")

    def test_only_the_exact_temporary_warning_is_ignored(self):
        reply = run(b"0\n", stderr=witness.warning(AT))
        self.assertEqual(witness.outcome(reply, AT), {"kind": "returned", "value": 0})
        reply["stderr"] += b"another warning\n"
        self.assertEqual(witness.outcome(reply, AT)["kind"], "other")
        self.assertEqual(witness.warning(AT), compare.module_warning(AT))

    def test_scalar_replay_does_not_confirm_wrong_failure(self):
        source = CASES["variants.false"].ail
        model = {"model": [{"name": "x", "value": "-1"}]}
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / "square.ail"
            for reply in (violation(name="other"), run(b"", 1, b"Error: execution failed: overflow\n")):
                observed = witness.replay_scalar(lambda *_: reply, source, "step", model, path)
                self.assertEqual(observed["status"], "inconclusive")

    def test_scalar_models_decode_exactly_or_not_at_all(self):
        source = CASES["variants.false"].ail
        for value, call in (("-5", "step((-5))"), ("(- 5)", "step((-5))"), ("7", "step(7)"),
                            ("9223372036854775808", None), ("x", None)):
            row = {"model": [{"name": "x", "sort": "Int", "value": value}]}
            self.assertEqual(witness.scalar_call(source, "step", row), call)
        self.assertIsNone(witness.scalar_call(source, "step", {"model": []}))


if __name__ == "__main__":
    unittest.main()
