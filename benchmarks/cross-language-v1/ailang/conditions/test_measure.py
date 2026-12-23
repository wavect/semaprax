import copy
import unittest
from types import SimpleNamespace

import measure


def fake_report():
    empty = measure.calendar.sha(b"")
    artifacts = {
        key: measure.calendar.sha(key.encode())
        for key in ("spx_sha256", "ailang_sha256", "native_sha256", "wasm_sha256")
    }
    planned = [("calendar", measure.expected_packed(measure.vectors()))] + [
        (row[0], row[4]) for row in measure.LAZY
    ]
    cases = []
    for name, value in planned:
        division = name.startswith("div_")
        for lang, key in (("spx", "spx_sha256"), ("ail", "ailang_sha256")):
            source = (
                measure.calendar_source(measure.calendar.FILES[lang].read_bytes(), lang)
                if name == "calendar"
                else measure.lazy_source(lang, name)
            )
            artifacts[key] = measure.calendar.sha(source)
        lanes = {}
        for lane in measure.LANES:
            status = (
                0
                if value is not None or lane == "wasm"
                else (71 if division else 70)
                if lane == "native"
                else 1
            )
            row = {
                "outcome": "returned"
                if value is not None
                else ("division_by_zero" if division else "requires_failed"),
                "exit": status,
                "stdout_sha256": measure.calendar.sha(f"{value}\n".encode())
                if value is not None and lane != "wasm"
                else empty,
                "stderr_sha256": empty,
            }
            if value is not None:
                row["value"] = str(value)
            if lane == "wasm":
                row["wasm_status"] = (
                    "returned"
                    if value is not None
                    else ("trap" if division else "contract_fail")
                )
                if value is None and not division:
                    row["wasm_code"] = 1
            lanes[lane] = row
        cases.append(
            {
                "case": name,
                "expected": None if value is None else str(value),
                "lanes": lanes,
                **artifacts,
            }
        )
    return {
        "schema": "semaprax.ailang-conditions.v1",
        "vectors": measure.vectors(),
        "independence_pairs": measure.verify_pairs(measure.vectors()),
        "cases": cases,
    }


class ConditionsTests(unittest.TestCase):
    def test_calendar_pairs_masking_and_source_binding(self):
        rows = measure.vectors()
        self.assertEqual(len(measure.verify_pairs(rows)), 3)
        self.assertEqual(rows[0]["evaluated_by_lazy_semantics"], [True, False, False])
        self.assertEqual(rows[2]["evaluated_by_lazy_semantics"], [True, True, True])
        for language in ("spx", "ail"):
            base = measure.calendar.FILES[language].read_bytes()
            source = measure.calendar_source(base, language)
            self.assertIn(b"leap(1900)", source)
            self.assertIn(b"leap(2000)", source)
            with self.assertRaises(ValueError):
                measure.calendar_source(
                    base.replace(b"400 == 0", b"400 != 0"), language
                )
        bad = copy.deepcopy(rows)
        bad[0]["leaves"][0] = 0
        with self.assertRaises(ValueError):
            measure.verify_pairs(bad)

    def test_short_circuit_cases_and_non_vacuous_refusals(self):
        for name, function, flag, value, expected in measure.LAZY:
            for language in ("spx", "ail"):
                source = measure.lazy_source(language, name)
                self.assertIn(function.encode() + b"(", source)
                self.assertIn(b"flag && rhs(value)", source)
                self.assertIn(b"flag || rhs(value)", source)
            self.assertEqual(
                expected is None,
                (function == "gate_and" and flag and value == 0)
                or (function == "gate_or" and not flag and value == 0),
            )
        with self.assertRaises(ValueError):
            measure.lazy_source("spx", "missing")
        with self.assertRaises(ValueError):
            measure.check_result(
                "interpreter",
                SimpleNamespace(returncode=0, stdout=b"1\n", stderr=b""),
                None,
            )

    def test_division_accepts_the_status_line_with_or_without_its_position(self):
        status = (
            b"single-file execution failed with language status "
            b"semaprax.status.v1/semaprax.arithmetic.v1/4 (division by zero)\n"
        )
        located = (
            b"  fault: 1 / value in probe.rhs\n  operands: 1 / 0\n"
            b"  source: conditions.spx:2:58\n"
        )

        def check(lane, code, stderr):
            proc = SimpleNamespace(returncode=code, stdout=b"", stderr=stderr)
            return measure.check_result(lane, proc, None, division=True)

        for stderr in (status, status + located):
            row = check("interpreter", 1, stderr)
            self.assertEqual(row["outcome"], "division_by_zero")
            self.assertEqual(row["stderr_sha256"], measure.calendar.sha(stderr))
        native = b"SEMAPRAX checked arithmetic failure: invalid division\n"
        for lane, code, stderr in (
            ("interpreter", 1, status + b"extra\n"),
            ("interpreter", 1, status + located + b"extra\n"),
            ("interpreter", 1, status + located.replace(b"1 / 0", b"1 / 2")),
            ("interpreter", 1, status.replace(b"/4", b"/5") + located),
            ("native", 71, native + located),
        ):
            with self.subTest(stderr=stderr), self.assertRaises(ValueError):
                check(lane, code, stderr)

    def test_report_rejects_reordered_lanes_and_wrong_selector(self):
        report = fake_report()
        self.assertTrue(measure.validate_report(report))
        for mutation in (
            "missing",
            "status",
            "selector",
            "stdout",
            "vector",
            "artifact",
        ):
            bad = copy.deepcopy(report)
            if mutation == "missing":
                del bad["cases"][0]["lanes"]["native"]
            if mutation == "status":
                bad["cases"][2]["lanes"]["interpreter"]["exit"] = 0
            if mutation == "selector":
                bad["cases"][2]["lanes"]["wasm"]["wasm_code"] = True
            if mutation == "stdout":
                bad["cases"][2]["lanes"]["native"]["stdout_sha256"] = (
                    measure.calendar.sha(b"wrong")
                )
            if mutation == "vector":
                bad["vectors"][0]["leaves"][0] = 0
            if mutation == "artifact":
                bad["cases"][0]["spx_sha256"] = measure.calendar.sha(b"unrelated")
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                measure.validate_report(bad)


if __name__ == "__main__":
    unittest.main()
