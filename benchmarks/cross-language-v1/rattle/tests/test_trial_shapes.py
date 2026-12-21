"""Recount should refuse malformed schedule identities before pairing attempts."""

from __future__ import annotations

import unittest

from rattle.common import EvidenceError
from rattle.recount import recount
from rattle.tests._support import fixture


class TrialShapes(unittest.TestCase):
    def refuse(self, path, values, code):
        for value in values:
            with self.subTest(path=path, value=value):
                doc, _ = fixture("trials.fixture.json")
                parent = doc
                for part in path[:-1]:
                    parent = parent[part]
                parent[path[-1]] = value
                with self.assertRaises(EvidenceError) as error:
                    recount(doc)
                self.assertEqual(error.exception.code, code)

    def test_trial_id_unique_even_across_different_blocks(self):
        self.refuse(("trials", 2, "trial_id"), ["t01"], "duplicate_trial_id")
        self.refuse(
            ("trials", 0, "trial_id"),
            [None, [], False, "", " t01", "t01\n"],
            "bad_trial_id",
        )
        self.refuse(
            ("trials", 0, "attempts", 0, "usage", 0, "receipt_id"),
            ["", " ", "u01\n", 1],
            "usage_receipt_unidentified",
        )

    def test_pair_and_ordinal_aliases(self):
        self.refuse(
            ("preregistration", "schedule", 0, "pair"),
            [True, 1.0, 0, -1, []],
            "bad_schedule_pair",
        )
        self.refuse(("trials", 0, "pair"), [True, 1.0, []], "unscheduled_trial")
        self.refuse(("trials", 0, "order_position"), [True, 1.0], "order_mismatch")
        self.refuse(
            ("trials", 0, "attempts", 0, "attempt"), [True, 1.0], "dropped_attempt"
        )

    def test_preregistration(self):
        for field in ("max_attempts", "timeout_s", "sample_size_pairs_per_task"):
            self.refuse(
                ("preregistration", field),
                [True, 3.0, 0, -1, "3", None],
                f"bad_{field}",
            )
        self.refuse(
            ("preregistration", "authorized_real_trials"),
            [1, "yes"],
            "bad_trial_authorization",
        )
        self.refuse(
            ("preregistration", "prompt_sha256"), [[1]], "preregistration_unpinned"
        )
        self.refuse(
            ("preregistration", "acceptance_boundary", "rattle"),
            [False, [[]], ["focused_check"] * 2],
            "bad_acceptance_boundary",
        )

    def test_valid_but_unequal_boundaries_are_reported(self):
        doc, _ = fixture("trials.fixture.json")
        doc["preregistration"]["acceptance_boundary"]["rattle"] = ["focused_check"]
        report = recount(doc)
        self.assertIn(
            "acceptance_boundaries_not_equivalent",
            report["comparative_claim"]["reasons"],
        )

    def test_nested_records(self):
        self.refuse(
            ("preregistration", "schedule", 0), [None, []], "bad_schedule_block"
        )
        self.refuse(("preregistration", "schedule", 0, "task"), [{}], "unknown_task")
        self.refuse(("trials",), [{}, "bad"], "bad_trials")
        self.refuse(("trials", 0), [None, []], "bad_trial")
        self.refuse(("trials", 0, "attempts"), [{}, [False]], "dropped_attempt")
        root = ("trials", 0, "attempts", 0)
        self.refuse(
            root + ("protected_violations",), [{}, [[]]], "unknown_protected_violation"
        )
        self.refuse(root + ("usage", 0), [False, []], "bad_usage_receipt")
        self.refuse(
            root + ("context_tokens",), [[], {"typo": 12}], "bad_context_tokens"
        )
        self.refuse(root + ("phases",), [[], None], "bad_attempt_phases")
        self.refuse(root + ("phases", "focused_check"), [None, 42], "bad_phase")
        self.refuse(
            root + ("first_actionable_diagnostic_ms",),
            [True, 1.0, -1],
            "expected_nonnegative_integer_or_null",
        )

    def test_timeout_cannot_be_credited_as_accepted(self):
        field = ("trials", 0, "attempts", 0, "timed_out")
        self.refuse(field, [1, ""], "bad_attempt_timeout")
        self.refuse(field, [True], "unverified_presented_as_verified")
