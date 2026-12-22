"""The v1 task manifest cannot redefine acceptance or its own oracle."""

from __future__ import annotations

import copy
import pathlib
import tempfile
import unittest
from unittest.mock import patch

from rattle import tasks
from rattle.common import EvidenceError, canonical, sha256


class FrozenTasks(unittest.TestCase):
    def setUp(self):
        self.doc, _ = tasks.load_tasks()

    def refuse(self, doc, code):
        with patch.object(tasks, "load", return_value=(doc, "caller-digest")):
            with self.assertRaises(EvidenceError) as error:
                tasks.load_tasks()
            self.assertEqual(error.exception.code, code)

    def test_reformatted_manifest_keeps_exact_input_digest(self):
        raw = canonical(self.doc)
        with tempfile.TemporaryDirectory() as work:
            path = pathlib.Path(work) / "tasks.json"
            path.write_bytes(raw)
            self.assertEqual(tasks.load_tasks(path), (self.doc, sha256(raw)))

    def test_inventories_cannot_be_emptied_duplicated_or_reordered(self):
        for field, code in (
            ("steps", "step_inventory_mismatch"),
            ("acceptance_steps", "acceptance_step_inventory_mismatch"),
            ("protected_violations", "protected_violation_inventory_mismatch"),
        ):
            items = self.doc[field]
            for value in ([], items[1:], items[::-1], items + items[:1], [[]]):
                with self.subTest(field=field, value=value):
                    self.refuse({**self.doc, field: value}, code)
        for value in (None, [{}], self.doc["tasks"][::-1]):
            self.refuse(dict(self.doc, tasks=value), "task_inventory_mismatch")

    def test_semantically_consistent_edits_cannot_change_frozen_cases_or_claims(self):
        for change in (
            lambda t: t["hidden_cases"].pop(5),  # non-boundary, no mutant depends on it
            lambda t: t["hidden_cases"][5].update(args=[43]),
            lambda t: t["hidden_cases"].reverse(),
            lambda t: t["allowed_edits"].append("tests"),
            lambda t: t["common_properties"]["class-range"].update(statement="true"),
            lambda t: t.update(precondition="true"),
        ):
            doc = copy.deepcopy(self.doc)
            change(doc["tasks"][0])
            self.refuse(doc, "task_definition_drift")

    def test_validate_all_arguments_before_dispatch(self):
        for index, change, code in (
            (0, {"args": [True]}, "bad_case_arguments"),
            (0, {"args": [9.0]}, "bad_case_arguments"),
            (0, {"args": [-1001]}, "case_outside_domain"),
            (1, {"args": [10**30]}, "case_outside_domain"),
            (1, {"args": [-1]}, "case_outside_domain"),
            (2, {"args": [1]}, "bad_case_arguments"),
            (2, {"args": [1000, 0]}, "case_outside_domain"),
            (2, {"args": [1, 1001]}, "case_outside_domain"),
            (2, {"fn": []}, "unknown_case_function"),
        ):
            task = copy.deepcopy(self.doc["tasks"][index])
            task["hidden_cases"][-1].update(change)
            with (
                self.subTest(index=index, change=change),
                patch.object(tasks, "_run") as run,
            ):
                with self.assertRaisesRegex(EvidenceError, code):
                    tasks.spec_check(task)
                run.assert_not_called()

    def test_boolean_and_float_aliases_cannot_match_integer_values(self):
        for alias in (False, 0.0, "trap"):
            task = copy.deepcopy(self.doc["tasks"][1])
            task["hidden_cases"][0]["expect"] = alias
            with self.assertRaisesRegex(EvidenceError, "bad_case_expectation"):
                tasks.spec_check(task)
            task["hidden_cases"][0]["expect"] = 0
            task["domain"]["n"][0] = alias
            with self.assertRaisesRegex(EvidenceError, "oracle_domain_drift"):
                tasks.spec_check(task)
