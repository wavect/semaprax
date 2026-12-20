"""Offline controls for fixed shared-input and observed outcome parsing."""

import json
from types import SimpleNamespace
import unittest
import shared_inputs as shared


def kodo_result(variant):
    lines = []
    failures = []
    for i, value in enumerate(shared.INPUTS):
        failed = variant == "broken" and value > 100
        lines.append(f"test case_{i:02} ... {'FAILED' if failed else 'ok'}\n")
        if failed:
            failures.append(
                f"assertion failed: assert_eq\n  left:  {value - 1}\n  right: {value}\n"
            )
    count = len(failures)
    lines.append(
        f"\ntest result: {'FAILED' if count else 'ok'}. {len(shared.INPUTS) - count} passed; {count} failed; 0 skipped; 0 todo; {len(shared.INPUTS)} total\n"
    )
    return SimpleNamespace(
        returncode=0, stdout="".join(lines).encode(), stderr="".join(failures).encode()
    )


class SharedInputs(unittest.TestCase):
    def test_exact_fixtures_and_signed_literal_generation(self):
        self.assertIn(-1000, shared.INPUTS)
        self.assertIn(101, shared.INPUTS)
        self.assertIn(9223372036854775807, shared.INPUTS)
        for variant in ("valid", "broken"):
            original = (shared.HERE / f"{variant}.ko").read_bytes()
            generated = shared.kodo_program(original)
            self.assertIn(b"identity((0 - 1000))", generated)
            self.assertNotIn(b"@property(", generated)
            with self.assertRaises(ValueError):
                shared.kodo_program(original + b" ")
            with self.assertRaises(ValueError):
                shared.kodo_program(original, (0,))

    def test_lifecycle_and_incorrect_values_refuse(self):
        for variant in ("valid", "broken"):
            result = kodo_result(variant)
            rows = shared.kodo_rows(result, variant)
            self.assertEqual(
                [x["input"] for x in rows], [str(x) for x in shared.INPUTS]
            )
            for fake in (
                SimpleNamespace(
                    returncode=1, stdout=result.stdout, stderr=result.stderr
                ),
                SimpleNamespace(
                    returncode=0, stdout=result.stdout + b"extra", stderr=result.stderr
                ),
                SimpleNamespace(
                    returncode=0,
                    stdout=result.stdout.replace(b"case_00", b"case_01"),
                    stderr=result.stderr,
                ),
                SimpleNamespace(
                    returncode=0, stdout=result.stdout, stderr=result.stderr + b"extra"
                ),
            ):
                with self.assertRaises(ValueError):
                    shared.kodo_rows(fake, variant)

    def test_checked_return_postcondition_and_unrelated_failure(self):
        returned = {
            "outcome": {"kind": "returned", "type": "i64", "value": "101"},
            "interpreter": "hash",
        }
        self.assertEqual(shared.spx_row("valid", 101, returned)["actual"], "101")
        with self.assertRaises(ValueError):
            shared.spx_row(
                "valid",
                101,
                {
                    "outcome": dict(returned["outcome"], value="100"),
                    "interpreter": "hash",
                },
            )
        failed = {"outcome": shared.regression.POST, "interpreter": "hash"}
        self.assertEqual(
            shared.spx_row("broken", 101, failed)["outcome"], "postcondition_failed"
        )
        with self.assertRaises(ValueError):
            shared.spx_row(
                "broken",
                101,
                {"outcome": {"kind": "fuel_exhausted"}, "interpreter": "hash"},
            )
        with self.assertRaises(ValueError):
            shared.spx_row("broken", 101, returned)

    def test_empty_is_not_success_and_forged_counts_refuse(self):
        summary = {
            "event": "summary",
            "total": 0,
            "passed": 0,
            "failed": 0,
            "skipped": 0,
            "todo": 0,
        }
        result = SimpleNamespace(
            returncode=0, stdout=json.dumps(summary).encode(), stderr=b""
        )
        self.assertEqual(shared.empty_control(result)["total"], 0)
        for changed in (
            dict(summary, total=1),
            dict(summary, total=False),
            dict(summary, event="pass"),
        ):
            with self.assertRaises(ValueError):
                shared.empty_control(
                    SimpleNamespace(
                        returncode=0, stdout=json.dumps(changed).encode(), stderr=b""
                    )
                )
        with self.assertRaises(ValueError):
            shared.empty_control(
                SimpleNamespace(returncode=0, stdout=result.stdout, stderr=b"failure")
            )
