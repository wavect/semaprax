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


class Attribution(unittest.TestCase):
    def test_complete_truncated_and_unattributed(self):
        source = b"source"
        nodes = {
            "callee": {
                "calls": [],
                "requires_graph": [],
                "ensures_graph": [{"id": "clause"}],
            },
            "root": {
                "calls": ["callee"],
                "requires_graph": [],
                "ensures_graph": [{"id": "root-clause"}],
            },
            "unrelated": {
                "calls": [],
                "requires_graph": [],
                "ensures_graph": [{"id": "other"}],
            },
        }
        expected = mutation.regression.POST
        event = {
            "function": "callee",
            "phase": "ensures",
            "clause": "clause",
            "outcome": "failed",
        }
        doc = {
            "schema": "semaprax.contract-trace.v1",
            "revision": "rev",
            "source": mutation.regression.framed(
                b"semaprax.interpret.source.v1", source
            ),
            "function": "root",
            "outcome": expected,
            "events": [event],
            "dropped": 0,
        }

        def observe(value):
            return mutation.attribution(
                value, source, "rev", "root", nodes, expected, 1, "digest"
            )

        self.assertEqual(
            observe(doc),
            {
                "status": "attributed",
                "function": "callee",
                "clause": "clause",
                "trace": "digest",
            },
        )
        self.assertEqual(observe({**doc, "dropped": 1})["status"], "truncated")
        self.assertEqual(observe({**doc, "events": []})["status"], "unattributed")
        root_event = {**event, "function": "root", "clause": "root-clause"}
        self.assertEqual(observe({**doc, "events": [root_event]})["function"], "root")
        for bad in (
            {**doc, "source": "stale"},
            {**doc, "revision": "stale"},
            {**doc, "events": [{**event, "clause": "unknown"}]},
            {**doc, "events": [{**event, "function": "unrelated", "clause": "other"}]},
            {**doc, "outcome": {"kind": "returned", "value": 0}},
        ):
            with self.assertRaises((ValueError, KeyError, TypeError)):
                observe(bad)


@unittest.skipUnless(SPX, "set SPX for live mutation CLI")
class Live(unittest.TestCase):
    def test_callee_failure_is_not_assigned_to_the_assertion_root(self):
        with tempfile.TemporaryDirectory() as work:
            base, mutant = (Path(work) / name for name in ("base.spx", "mutant.spx"))
            for name, output in (("weak-baseline", base), ("weak-detected", mutant)):
                raw = (FIXTURES / (name + ".spx")).read_bytes()
                header = b"fn choose(x: i64) -> i64"
                output.write_bytes(
                    raw.replace(
                        header, header + b"\n    ensures result == 10 || result == 20"
                    )
                )
            data, status = mutation.run(
                Path(SPX),
                base,
                FIXTURES / "weak-roots.json",
                "demo.choose",
                [("detected", mutant)],
                trace_failures=True,
            )
            self.assertEqual(status, 0)
            case = json.loads(data)["mutants"][0]["cases"][0]
            self.assertEqual(case["id"], "test.zero")
            self.assertEqual(case["attribution"]["function"], "demo.choose")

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
        traced = subprocess.run(
            [*command, "--trace-failures"], capture_output=True, timeout=300
        )
        self.assertEqual(traced.returncode, 4, traced.stderr)
        traced_doc = json.loads(traced.stdout)
        self.assertEqual(traced_doc["schema"], "semaprax.assertion-mutations.v2")
        detected = next(
            item for item in traced_doc["mutants"] if item["name"] == "detected"
        )
        self.assertEqual(detected["cases"][0]["attribution"]["function"], "test.zero")
        self.assertTrue(
            any(
                row.get("attribution", {}).get("status") == "attributed"
                for row in detected["cases"]
            )
        )
        with tempfile.TemporaryDirectory() as work:
            receipt = Path(work) / "receipt.json"
            receipt.write_bytes(traced.stdout)
            replay = subprocess.run(
                [*command, "--trace-failures", "--verify", str(receipt)],
                capture_output=True,
                timeout=300,
            )
            self.assertEqual(
                (replay.returncode, replay.stdout), (4, traced.stdout), replay.stderr
            )
            mismatch = subprocess.run(
                [*command, "--verify", str(receipt)], capture_output=True, timeout=300
            )
            self.assertEqual((mismatch.returncode, mismatch.stdout), (1, b""))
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
