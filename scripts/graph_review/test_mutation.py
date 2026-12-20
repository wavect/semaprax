"""Mutation candidate isolation, outcome distinctions, and live CLI replay."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import mutation

SPX = os.getenv("SPX")
HERE = Path(__file__).resolve().parent
FIXTURES = HERE.parents[1] / "benchmarks/cross-language-v1/kodo/mutation_comparison"


def fn(body):
    return {
        "id": "target",
        "persistent": True,
        "body": {"kind": "int", "value": body},
        "calls": [],
        "ensures_graph": [],
    }


class Admission(unittest.TestCase):
    def test_disconnected_automatic_target_is_refused(self):
        for before, after in ((False, False), (True, False), (False, True)):
            root = {"id": "test", "calls": []}
            base = {"target": dict(fn("1"), persistent=before), "test": root}
            changed = {"target": dict(fn("2"), persistent=after), "test": root}
            self.assertEqual(
                mutation.check_candidate(
                    base, changed, "same", "same", "target", ["test"]
                ),
                "invalid_target",
            )

    def test_only_requested_body_changes(self):
        old = {"target": fn("1"), "test": {"id": "test", "body": "assert"}}
        changed = {"target": fn("2"), "test": {"id": "test", "body": "assert"}}
        self.assertIsNone(
            mutation.check_candidate(old, changed, "same", "same", "target", ["test"])
        )
        self.assertEqual(
            mutation.check_candidate(old, old, "same", "same", "target", ["test"]),
            "no_body_change",
        )
        self.assertEqual(
            mutation.check_candidate(old, changed, "old", "new", "target", ["test"]),
            "changed_inventory",
        )
        self.assertEqual(
            mutation.check_candidate(old, changed, "same", "same", "test", ["test"]),
            "invalid_target",
        )
        altered = {"target": fn("2"), "test": {"id": "test", "body": "weakened"}}
        self.assertEqual(
            mutation.check_candidate(old, altered, "same", "same", "target", ["test"]),
            "changed_other_function",
        )
        altered = {
            "target": dict(fn("2"), ensures_graph=[{"kind": "bool", "value": True}]),
            "test": old["test"],
        }
        self.assertEqual(
            mutation.check_candidate(old, altered, "same", "same", "target", ["test"]),
            "changed_target_interface",
        )

    def test_never_treat_inconclusive_as_kill_or_survivor(self):
        self.assertEqual(mutation.matrix_status([{"outcome": "returned"}]), "survived")
        self.assertEqual(
            mutation.matrix_status([{"outcome": "postcondition_failed"}]),
            "detected_contract_failure",
        )
        self.assertEqual(
            mutation.matrix_status([{"outcome": "runtime_failed"}]), "runtime_failure"
        )
        for kind in ("fuel_exhausted", "call_depth_exceeded", "unsupported"):
            self.assertEqual(
                mutation.matrix_status([{"outcome": kind}]), "inconclusive"
            )
        self.assertEqual(mutation.matrix_status([]), "inconclusive")

    def test_name_grammar(self):
        self.assertEqual(
            mutation.mutant_arg("case=/path/to/source"),
            ("case", Path("/path/to/source")),
        )
        for text in ("x", "bad name=/tmp/a", "=test", "bad="):
            with self.assertRaises(Exception):
                mutation.mutant_arg(text)


@unittest.skipUnless(SPX, "set SPX for live mutation CLI")
class Live(unittest.TestCase):
    def test_demo_positive_negative_and_stale(self):
        command = [
            sys.executable,
            "-I",
            "-B",
            str(HERE / "mutation.py"),
            "--compiler",
            SPX,
            "--baseline",
            str(FIXTURES / "weak-baseline.spx"),
            "--roots",
            str(FIXTURES / "weak-roots.json"),
            "--target",
            "demo.choose",
            "--mutant",
            f"detected={FIXTURES / 'weak-detected.spx'}",
            "--mutant",
            f"survivor={FIXTURES / 'weak-survivor.spx'}",
        ]
        result = subprocess.run(command, capture_output=True, timeout=300)
        self.assertEqual(result.returncode, 4, result.stderr)
        doc = json.loads(result.stdout)
        self.assertEqual(
            {x["name"]: x["status"] for x in doc["mutants"]},
            {"detected": "detected_contract_failure", "survivor": "survived"},
        )
        with tempfile.TemporaryDirectory() as work:
            receipt = Path(work) / "receipt.json"
            receipt.write_bytes(result.stdout)
            valid = subprocess.run(
                [*command, "--verify", str(receipt)], capture_output=True, timeout=300
            )
            self.assertEqual(
                (valid.returncode, valid.stdout), (4, result.stdout), valid.stderr
            )
            receipt.write_bytes(b"{}\n")
            stale = subprocess.run(
                [*command, "--verify", str(receipt)], capture_output=True, timeout=300
            )
            self.assertEqual(stale.returncode, 1)
            self.assertEqual(stale.stdout, b"")
            invalid = Path(work) / "invalid.spx"
            invalid.write_bytes(b"bad syntax")
            cmd = command[: command.index("--mutant")] + ["--mutant", f"bad={invalid}"]
            output = subprocess.run(cmd, capture_output=True, timeout=300)
            self.assertEqual(output.returncode, 4, output.stderr)
            self.assertEqual(
                json.loads(output.stdout)["mutants"][0]["reason"], "compile_refused"
            )
