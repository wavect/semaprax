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

    def test_square_constructor_value_must_match_unique_falsifier(self):
        replies = [violation(), run(b"0\n"), run(b"1\n"), run(b"0\n")]
        for n, expected in ((0, "confirmed"), (7, "disagreement")):
            model = [{"name": "d", "sort": "Input", "value": f"mk_Input({n})"}]
            result, _ = self.square(replies, model)
            self.assertEqual((result["reported_count"], result["status"]), (n, expected))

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


RECORDED = json.loads(path.with_name("matrix-macos-arm64.json").read_text())["cases"]
LEAP = "(result == ((((y % 4) == 0) && ((y % 100) != 0)) || ((y % 400) == 0)))"
FLAGS = ("((((result >= 0) && (result <= 3)) && (((result == 1) || (result == 3)) == (age >= 18)))"
         " && (((result == 2) || (result == 3)) == (total >= 100)))")
ZERO = run(b"", 1, b"Error: execution failed: RT001: integer division by zero at division.ail:5:7\n")


def fails(file, name, clause, phase="ensures"):
    return run(b"", 1, f"Error: execution failed: contract violation: {phase} failed in {name} at {file}.ail:4:3: {clause}\n".encode())


ADULT = fails("checkout", "adult", "(result == (age >= 18))")
STEP = fails("shipping", "step", "(n >= 0)", "requires")
# (case, function) -> (call, replies: witness, unchecked, neighbor[, caller guarantee])
PAIRS = {
    ("application_calendar.false", "leap"): (
        "if leap(500) then 1 else 0", [fails("calendar", "leap", LEAP), run(b"1\n"), run(b"1\n")]),
    ("application_checkout.false", "checkout_flags"): (
        "checkout_flags(18, 101)", [ADULT, run(b"2\n"), run(b"3\n"), fails("checkout", "checkout_flags", FLAGS)]),
    ("failure_path.false", "share"): ("share(0)", [ZERO, ZERO, run(b"100\n")]),
    ("nested_calls.false", "plan"): ("plan((-1))", [STEP, run(b"-1\n"), run(b"1\n")]),
    ("nested_calls.false", "total"): ("total({n: (-1), enabled: true})", [STEP, run(b"-1\n"), run(b"1\n")]),
    ("recursion.false", "down"): (
        "if down({count: 0, enabled: false}) then 1 else 0",
        [fails("countdown", "down", "(result == true)"), run(b"0\n"), run(b"1\n")]),
    ("utf8.false", "faulty"): (
        'if faulty({title: Some("éclair")}) then 1 else 0',
        [fails("record_text", "faulty", "(result == true)"), run(b"0\n"), run(b"1\n")]),
}


class RecordedWitnesses(unittest.TestCase):
    def replay(self, key, replies, **changes):
        name, function = key
        case, recorded = CASES[name], RECORDED[name]["ailang"]["functions"][function]
        row = {"model": recorded["model"], "reason_code": recorded["reason"]} | changes
        calls = []
        with tempfile.TemporaryDirectory() as root:
            def execute(target, checked):
                calls.append((target.read_text(), checked))
                return replies[len(calls) - 1]
            result = witness.replay_scalar(execute, case.ail, function, row, Path(root) / (case.module + ".ail"))
        return result, calls

    def test_every_recorded_model_replays_with_controls(self):
        for key, (call, replies) in PAIRS.items():
            with self.subTest(key):
                result, calls = self.replay(key, replies)
                self.assertEqual((result["status"], result["call"]), ("confirmed", call))
                self.assertEqual([checked for _, checked in calls], [True, False, True, True][:len(replies)])
                self.assertIn(f"{{ {call} }}", calls[0][0])
                self.assertEqual(calls[0][0], calls[1][0])

    def test_each_wrong_reply_blocks_confirmation(self):
        for key, (_, replies) in PAIRS.items():
            for index in range(len(replies)):
                for wrong in (run(b"", 1, b"Error: parse failure\n"), run(b"77\n"),
                              fails(CASES[key[0]].module, "other", "(result == true)")):
                    with self.subTest(key=key, index=index):
                        changed = replies[:index] + [wrong] + replies[index + 1:]
                        want = "disagreement" if index == 0 and wrong["exit"] == 0 else "inconclusive"
                        self.assertEqual(self.replay(key, changed)[0]["status"], want)

    def test_nested_site_needs_its_clause_phase_and_reason(self):
        key = ("nested_calls.false", "plan")
        rest = PAIRS[key][1][1:]
        for site in (fails("shipping", "step", "(n > 0)", "requires"), fails("shipping", "step", "(result >= 0)"),
                     fails("shipping", "total", "(n >= 0)", "requires")):
            self.assertEqual(self.replay(key, [site, *rest])[0]["status"], "inconclusive")
        self.assertEqual(self.replay(key, PAIRS[key][1], reason_code="counterexample")[0]["status"], "inconclusive")
        source = CASES[key[0]].ail
        self.assertTrue(witness.calls_along(source, "plan", ("total", "step")))
        self.assertFalse(witness.calls_along(source, "plan", ("step",)))

    def test_division_needs_zero_and_the_exact_operator(self):
        key = ("failure_path.false", "share")
        rest = PAIRS[key][1][1:]
        moved = ZERO | {"stderr": ZERO["stderr"].replace(b":5:7", b":5:3")}
        overflow = run(b"", 1, b"Error: execution failed: overflow\n")
        for reply in (moved, overflow):
            self.assertEqual(self.replay(key, [reply, *rest])[0]["status"], "inconclusive")
        four = [{"name": "parts", "sort": "Int", "value": "4"}]
        self.assertEqual(self.replay(key, PAIRS[key][1], model=four)[0]["status"], "inconclusive")

    def test_ambiguous_records_are_not_decoded(self):
        request = CASES["nested_calls.false"].ail
        for value in ("mk_Request(true, false)", "mk_Request(-1)", "mk_Other(true, -1)", "mk_Request(true, x)",
                      "{ n: 1 }", "{ n: 1, n: 2 }", "{ n: true, enabled: 1 }"):
            self.assertIsNone(witness.record(request, "Request", value), value)
        twins = b"module m\nexport type Pair = { a: int, b: int }\n"
        self.assertIsNone(witness.record(twins, "Pair", "mk_Pair(1, 2)"))
        self.assertEqual(witness.record(twins, "Pair", "{ b: 2, a: 1 }"), "{a: 1, b: 2}")
        text = CASES["utf8.false"].ail
        for value in (r'(mk_Input (Some "\x41"))', r'(mk_Input (Some "\u{a}"))', r'(mk_Input (Some "\u{22}"))',
                      "(mk_Input None)"):
            self.assertIsNone(witness.record(text, "Input", value), value)
        # A record outside the known pairs is still not replayed.
        other = request.replace(b"module shipping", b"module other")
        row = {"model": [{"name": "r", "value": "mk_Request(true, -1)"}]}
        self.assertEqual(witness.replay_scalar(None, other, "total", row, AT)["status"], "not_replayed")

    def test_clause_structure_ignores_only_redundant_parentheses(self):
        same = witness.normalized
        self.assertEqual(same("a && b && c == 1"), same("((a && b) && (c == 1))"))
        self.assertNotEqual(same("a && (b || c)"), same("a && b || c"))
        self.assertNotEqual(same("a - (b - c)"), same("a - b - c"))
        for clause in ("a == b == c", "!a", "f(a)", 'a == "x"', "a,", ""):
            self.assertIsNone(same(clause), clause)


if __name__ == "__main__":
    unittest.main()
