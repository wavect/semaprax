"""Offline controls for the hosted budget comparison evidence."""

import json
import unittest
import compare


class Comparison(unittest.TestCase):
    def test_exact_eight_sources_and_expected_publication(self):
        self.assertEqual(
            list(compare.budgets.CASES),
            ["exact", "over", "atmin", "both", "zero", "under", "two", "usercall"],
        )
        for name in compare.budgets.CASES:
            source = compare.spx_source(name)
            result = compare.expected(name)
            self.assertIn(b"byte_range(input, 0usize, byte_len(input))", source)
            self.assertEqual(result["used"][1], 1)
            self.assertEqual(result["stderr_hex"], "")
            if name in ("over", "zero", "under"):
                self.assertEqual(result["outcome"], "budget_failure")
                self.assertEqual(result["stdout_hex"], "")
            else:
                self.assertEqual(result["outcome"], "returned_true")
                self.assertEqual(
                    result["stdout_hex"], "410a" * compare.budgets.CASES[name][1]
                )
        self.assertIn(b'@id("demo.helper")', compare.spx_source("usercall"))
        self.assertNotIn(b'@id("demo.helper")', compare.spx_source("exact"))
        with self.assertRaises(ValueError):
            compare.spx_source("other")

    def test_wrong_scope_usage_publication_or_truncation_are_refused(self):
        for name in compare.budgets.CASES:
            good = compare.expected(name)
            data = (json.dumps(good, separators=(",", ":")) + "\n").encode()
            self.assertEqual(compare.validate_driver(name, 0, data, b""), good)
            variants = [
                dict(good, used=[0, 0, 0, 0]),
                dict(good, stderr_hex="41"),
                dict(good, truncated=True),
                dict(good, completed=int(good["completed"])),
                dict(good, entry="wrong"),
                dict(good, stdout_hex="ff"),
                dict(good, events=[]),
                dict(good, policy={"invocation": {}, "helper": None}),
            ]
            if good["failure"] is not None:
                variants.append(
                    dict(good, failure={**good["failure"], "scope": "wrong"})
                )
            for bad in variants:
                with self.assertRaises(ValueError):
                    compare.validate_driver(
                        name, 0, (json.dumps(bad) + "\n").encode(), b""
                    )
            for status, output, error in [
                (1, data, b""),
                (0, data, b"error"),
                (0, data[:-1], b""),
                (0, b'{"case":"x","case":"y"}\n', b""),
            ]:
                with self.assertRaises(ValueError):
                    compare.validate_driver(name, status, output, error)

    def test_nested_minimum_and_runtime_publication_are_distinct(self):
        self.assertIsNone(compare.expected("usercall")["failure"])
        self.assertEqual(compare.budgets.CASES["usercall"][2], 1)
        self.assertEqual(compare.expected("under")["failure"]["kind"], "minimum")
        self.assertEqual(compare.expected("under")["used"][2], 1)
        self.assertEqual(compare.expected("under")["stdout_hex"], "")
        self.assertEqual(compare.budgets.CASES["under"][3], b"A\n")
