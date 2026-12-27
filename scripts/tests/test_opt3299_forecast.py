"""Offline transcript controls for original-cap refusal attribution."""
import copy
import json
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

with patch.object(sys, "path", [str(Path(__file__).resolve().parents[1]), *sys.path]):
    import opt3299_forecast as probe


def fixture(name):
    count, source = probe.OWNERS[name]
    rows = []
    for i in range(count):
        row = dict(application=name, module_index=i, path=f"{i:02}.spx", pass_id=4,
                   schema=probe.MODULE, receiving=2, retired_scratch_bytes=0, hir_term_order=probe.TERMS,
                   covered_expressions=0, maximum_covered_function=0, covered_functions=0,
                   component_order=probe.ORDER, proof_byte_order="call_proof,shared_callee_proof")
        row.update(dict.fromkeys(probe.CHECKS, True))
        for arm in ("full", "retained"):
            fixed = 40_000_000 if i < 2 else 50
            terms = [fixed, 1, 2, 3, 4, 5, fixed + 15]
            amounts = [0] * 19
            amounts[10:14] = [fixed, 5, 4, terms[-1]]
            amounts[17:] = [3, terms[-1]]
            row.update({f"actual_{arm}_path": row["path"], f"actual_{arm}_hir_terms": terms,
                        f"actual_{arm}_components": amounts, f"actual_{arm}_proof_bytes": [1, 2]})
        row.update(full_hir=terms[-1], retained_hir_before_scratch=terms[-1],
                   full_cost=terms[-1]+2, retained_cost=terms[-1]+2)
        rows.append(row)
    step = dict(schema=probe.STEP, application=name, pass_id=4, limit=probe.CAP, expected_modules=count,
                complete_live_components=True, would_refuse=True, module_index=1, phase="resolve",
                sorted_step=1, retained_before=40000017, full_cost=40000017, retained_cost=40000017,
                additional=40000017, total=80000034)
    help_text = ("1 earlier module(s) retain 40000017 bytes of filtered output, and resolving `01.spx` "
                 "adds its complete 40000017-byte forecast, which exceeds the 67108864-byte budget.")
    owner = dict(schema=probe.OWNER, application=name, source=source,
                 message=probe.LIMIT, code="SPX-G171", help=help_text)
    if name == probe.SHIFT:
        log = (f"test {probe.CASES['ShiftSim15']} ... FAILED\n"
               f'code: "SPX-G171", severity: Error, message: "{probe.LIMIT}", '
               f'path: None, span: None, help: Some("{help_text}")\ntest result: FAILED.\n')
    else:
        log = f"error[SPX-G171]: {probe.LIMIT}\n  help: {help_text}\n"
    return [owner, step, *rows], log


def capture(name):
    rows, log = fixture(name)
    prefix = dict(schema=probe.PREFIX, application=name, pass_id=4, path="00.spx",
                  module_index=0, sorted_step=0, retained_before=0, peak_after=40000017,
                  full_cost=40000017, retained_cost=40000017, retained_after=40000017)
    marker = dict(schema=probe.PASS, application=name, pass_id=4, completed=False, execution_mode=6)
    return rows + [prefix, marker], log


class Forecast(unittest.TestCase):
    def test_refused_pass_prefix_and_scratch_are_independent(self):
        a, b = [capture(name) for name in probe.OWNERS]
        for fault in ("pass", "mode", "done", "peak", "missing", "scratch"):
            rows = copy.deepcopy(a[0])
            if fault == "pass":
                for row in rows[1:-2]:
                    row["pass_id"] += 1
            elif fault == "mode":
                rows[-1]["execution_mode"] = 5
            elif fault == "done":
                rows[-1]["completed"] = True
            elif fault == "peak":
                rows[-2]["peak_after"] += 1
            elif fault == "missing":
                del rows[-2]
            else:
                rows[-3]["retired_scratch_bytes"] += 1
                rows[-3]["retained_cost"] -= 1
            with self.subTest(fault=fault), self.assertRaises(ValueError):
                probe.read(map(json.dumps, rows+b[0]), a[1]+b[1])

    def test_complete_retention_is_separate_from_last_step(self):
        a, b = [capture(name) for name in probe.OWNERS]
        first, second = probe.read(map(json.dumps, a[0]+b[0]), a[1]+b[1])
        self.assertEqual(first["first_refusal"]["total"], 80000034)
        self.assertEqual(first["retained_sum"], 80000034 + 14 * 67)
        self.assertEqual(second["retained_sum"], 80000034 + 10 * 67)
        self.assertEqual(second["before_retirement"]["identity_occurrence"], 60)

    def test_order_and_equations_are_required_even_after_the_refusal(self):
        rows, log = fixture(probe.SHIFT)
        for bad in (rows[:-1], rows + rows[-1:], rows[:-2]+rows[-2:][::-1], rows[:-1]+rows[-2:-1]):
            with self.assertRaises(ValueError):
                probe.reconcile(probe.SHIFT, bad, log)
        for index, key, wrong in ((0, "source", "0"*64), (1, "total", 1), (1, "limit", probe.CAP*2),
                                  (1, "module_index", 0), (1, "sorted_step", 0), (-1, "pass_id", 5),
                                  (2, "module_index", False), (3, "pass_id", 4.0),
                                  (-1, "component_order", "other"), (-1, "proof_byte_order", ""),
                                  (2, "component_equations_valid", False),
                                  (-1, "actual_full_proof_bytes", [0, 3]), (-1, "receiving", 3),
                                  (-1, "retired_scratch_bytes", 1), (-1, "actual_full_path", "other")):
            bad = copy.deepcopy(rows)
            bad[index][key] = wrong
            with self.subTest(key=key), self.assertRaises(ValueError):
                probe.reconcile(probe.SHIFT, bad, log)

    def test_unmatched_owner_or_duplicate_evidence_is_rejected(self):
        for name in probe.OWNERS:
            rows, log = fixture(name)
            for bad in ("", log + log, log.replace("40000017", "40000018")):
                with self.assertRaises(ValueError):
                    probe.reconcile(name, rows, bad)
        with self.assertRaises(ValueError):
            probe.read(['{"schema":"one","schema":"two"}'], "")


def validation_case(outcome):
    """Independent 12-module receipt. One nonempty directory, scratch max 74."""
    name = probe.NORMAL
    records, _ = fixture(name)
    owner, step, *modules = records
    owner.update(directory_fixed=128, directory_entry=16)
    late = outcome == "validation_forecast_refused"
    peak = probe.CAP + int(late)
    retained = peak - 218
    # Put the only covered function in the first module. Its retired scratch
    # is live again during validation. No individual module exceeds CAP.
    for index, row in enumerate(modules[:2]):
        charge = (retained - 11 * 67 + 74) if index == 0 else 67
        row.update(full_hir=charge-2, retained_hir_before_scratch=charge-2,
                   full_cost=charge, retained_cost=charge)
        for arm in ("full", "retained"):
            terms = row[f"actual_{arm}_hir_terms"]
            components = row[f"actual_{arm}_components"]
            terms[0] = components[10] = charge-17
            terms[6] = components[13] = components[18] = charge-2
    modules[0].update(covered_expressions=1, maximum_covered_function=1, covered_functions=1,
                      retired_scratch_bytes=74, retained_cost=retained - 11 * 67)
    step.update(module_index=None, phase="later_validation", sorted_step=None, full_cost=None,
                retained_cost=None, retained_before=retained, maximum_scratch_bytes=74,
                directory_bytes=144, additional=218, total=peak, would_refuse=late)
    history, running, maximum = [], 0, 0
    for i, row in enumerate(modules):
        maximum = max(maximum, running + row["full_cost"])
        history.append(dict(schema=probe.PREFIX, application=name, pass_id=4, path=row["path"],
                            module_index=i, sorted_step=i, retained_before=running, peak_after=maximum,
                            full_cost=row["full_cost"], retained_cost=row["retained_cost"],
                            retained_after=running + row["retained_cost"]))
        running += row["retained_cost"]
    history.append(dict(schema=probe.PASS, application=name, pass_id=4, completed=not late,
                        complete_attribution=not late, execution_mode=6, global_peak=None if late else peak,
                        retained_sum=None if late else retained, winning_module_index=None,
                        winning_term=None if late else "later_validation"))
    if outcome == "manifest_check_passed":
        owner.update(code=None, message=None, help=None)
        log = "verified project catalog-normalizer (sha256:" + "1"*64 + ")\n- Normalizer — check passed\n"
    else:
        if late:
            text = (f"final retained-validation forecast: all 12 module(s) retain {retained} bytes of "
                    "filtered output, and one function's maximum rebuild scratch plus the canonical "
                    "lookup directory requires 218 more bytes beside that complete retained output, "
                    f"which exceeds the {probe.CAP}-byte budget.")
        else:
            text = ("live graph construction, not the static admission pre-charge, exceeded the budget: "
                    f"the pre-charge forecast {peak} bytes for 12 module(s) and fit within {probe.CAP}, "
                    "with a.spx the largest.")
        owner["help"] = text
        log = f"error[SPX-G171]: {probe.LIMIT}\n  help: {text}\n- Normalizer — refused at 64 MiB (unqualified)\n"
    return records + history, log


class LaterValidation(unittest.TestCase):
    def test_exact_limit_one_over_and_live_failure_are_distinct(self):
        first, prefix = capture(probe.SHIFT)
        for kind in ("validation_forecast_refused", "live_refused", "manifest_check_passed"):
            rows, log = validation_case(kind)
            result = probe.read(map(json.dumps, first + rows), prefix + log)[1]
            self.assertEqual(result["outcome"], kind)
            self.assertEqual(result["retained_shortfall"], 0)
            self.assertEqual(result["first_refusal"] is None, kind != "validation_forecast_refused")

    def test_contradictory_later_evidence_is_rejected(self):
        first, prefix = capture(probe.SHIFT)
        for kind in ("validation_forecast_refused", "live_refused", "manifest_check_passed"):
            rows, log = validation_case(kind)
            for i, key, wrong in ((0, "directory_fixed", 127), (1, "maximum_scratch_bytes", 0),
                                  (1, "sorted_step", 12), (1, "total", 0), (1, "additional", 219),
                                  (1, "would_refuse", 1), (-2, "peak_after", 0),
                                  (-1, "completed", kind == "validation_forecast_refused")):
                bad = copy.deepcopy(rows)
                bad[i][key] = wrong
                with self.subTest(kind=kind, key=key), self.assertRaises(ValueError):
                    probe.read(map(json.dumps, first + bad), prefix + log)
            for bad in ("", log + log, log.replace("Normalizer", "another")):
                with self.subTest(kind=kind), self.assertRaises(ValueError):
                    probe.read(map(json.dumps, first + rows), prefix + bad)

    def test_both_original_refusal_snapshots_round_trip(self):
        base = Path(__file__).resolve().parents[2] / "docs/evidence/opt-legacy-20261227"
        for revision in ["e41f56a87", "f1da761a0"]:
            root = base / f"forecast-{revision}"
            with (root / "rows.jsonl").open() as stream:
                report = probe.read(stream, (root / "owners.txt").read_text())
            self.assertEqual(json.dumps(report, indent=2, sort_keys=True) + "\n",
                             (root / "forecast.json").read_text())
