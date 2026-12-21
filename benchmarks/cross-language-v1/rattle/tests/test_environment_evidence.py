"""Admission checks for paired Rattle task and worker receipts."""

import unittest

from rattle.common import EvidenceError
from rattle.qualify import check_environment, qualify
from rattle.tests._support import fixture


class EnvironmentEvidence(unittest.TestCase):
    def setUp(self):
        self.doc, _ = fixture("qualification.fixture.json")
        self.env = self.doc["environment"]
        self.arms = self.doc["arms"]["bounded-scalar-classifier-v1"]
        self.record = self.arms["semaprax"]

    def test_frozen_fixture_stays_identical_and_cannot_score(self):
        doc, digest = fixture("qualification.fixture.json")
        expected, _ = fixture("qualified.fixture.json")
        self.assertEqual(qualify(doc, digest), expected)
        self.assertFalse(expected["scoring_admitted"])

    def test_zero_memory_is_a_fixture_placeholder_only(self):
        self.assertTrue(qualify(self.doc)["all_tasks_qualified"])
        self.doc["evidence_class"] = "real"
        report = qualify(self.doc)
        self.assertFalse(report["scoring_admitted"])
        self.assertIn("hardware_unrecorded", report["lanes"]["rattle"]["reasons"])
        self.assertEqual(
            check_environment(self.env, list(self.record["steps"])), report["lanes"]
        )

    def test_memory_is_an_integer_count(self):
        for memory in (True, False, -1, 0.0, "1234"):
            with self.subTest(memory=memory):
                self.env["hardware"]["memory_bytes"] = memory
                report = qualify(self.doc)
                self.assertFalse(report["all_tasks_qualified"])
                self.assertIn(
                    "hardware_unrecorded", report["lanes"]["semaprax"]["reasons"]
                )
        self.env["hardware"]["memory_bytes"] = 1024**3
        self.assertTrue(qualify(self.doc)["all_tasks_qualified"])

    def test_cache_identity_is_unambiguous_and_component_based(self):
        self.env["caches"]["rattle"] = "/cache/r"
        for path in (
            "/",
            "//cache/r",
            "/cache//r",
            "/cache/r",
            "/cache/r/",
            "/cache/./r",
            "/a/../cache/r",
            "/cache",
            "/cache/r/tmp",
            "/cache/r\x00else",
            "cache/tmp",
        ):
            with self.subTest(path=path):
                self.env["caches"]["semaprax"] = path
                report = qualify(self.doc)
                self.assertFalse(report["all_tasks_qualified"])
                self.assertEqual(report["lanes"]["semaprax"]["status"], "unavailable")
        self.env["caches"]["semaprax"] = "/cache/r2"
        self.assertTrue(qualify(self.doc)["all_tasks_qualified"])

    def test_counts_require_integers_and_exact_denominators(self):
        counts = self.record["hidden_cases"]
        for key in ("total", "passed"):
            old = counts[key]
            for value in (float(old), True, old + 1, -1, "9"):
                with self.subTest(key=key, value=value):
                    counts[key] = value
                    self.assertFalse(qualify(self.doc)["all_tasks_qualified"])
            counts[key] = old

    def test_unrecognized_arm_command_step_mutant_or_column(self):
        for mapping in (
            self.arms,
            self.env["commands"],
            self.env["commands"]["rattle"],
            self.record["steps"],
            self.record["mutants"],
            self.record["columns"],
            self.record["hidden_cases"],
        ):
            mapping["unexpected"] = "pass"
            with self.assertRaises(EvidenceError):
                qualify(self.doc)
            del mapping["unexpected"]

    def test_malformed_nested_records_refuse_without_attribute_errors(self):
        for container, key in (
            (self.doc, "environment"),
            (self.doc, "arms"),
            (self.env, "hardware"),
            (self.env, "worker"),
            (self.env, "proof_tools"),
            (self.env, "caches"),
            (self.env["commands"], "rattle"),
            (self.doc["arms"], "bounded-scalar-classifier-v1"),
            (self.arms, "semaprax"),
            (self.record, "steps"),
            (self.record, "columns"),
            (self.record, "property_meanings"),
            (self.record, "hidden_cases"),
            (self.record, "mutants"),
        ):
            original = container[key]
            for value in ([], 1):
                with self.subTest(key=key, value=value):
                    container[key] = value
                    with self.assertRaisesRegex(EvidenceError, "expected_object"):
                        qualify(self.doc)
            container[key] = original
