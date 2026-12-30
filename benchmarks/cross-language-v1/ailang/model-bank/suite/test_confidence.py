"""Deterministic confidence summaries over explicit model attempts."""

import copy
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import confidence  # noqa: E402


def sample(identifier, task, model, status, raw=None, repaired=None):
    return dict(
        id=identifier, task=task, model=model, status=status, raw=raw, repaired=repaired
    )


def dataset():
    tasks = ["b", "a"]
    models = ["y", "x"]
    return dict(
        schema="semaprax.model-confidence-input.v1",
        tasks=tasks,
        models=models,
        inventory=confidence.inventory_digest(tasks, models),
        samples=[
            sample("one", "a", "x", "answered", "passed", "failed"),
            sample("two", "a", "x", "answered", "failed"),
            sample("three", "a", "x", "unavailable"),
            sample("four", "a", "y", "refused"),
        ],
    )


class ConfidenceTests(unittest.TestCase):
    def test_wilson_counts_and_unavailable(self):
        report = confidence.score(dataset())
        self.assertEqual(report["schema"], "semaprax.model-confidence.v1")
        rows = {(row["task"], row["model"]): row for row in report["rows"]}
        self.assertEqual(list(rows), [("a", "x"), ("a", "y"), ("b", "x"), ("b", "y")])
        row = rows[("a", "x")]
        self.assertEqual(
            (row["attempted"], row["answered"], row["refused"], row["unavailable"]),
            (3, 2, 0, 1),
        )
        self.assertEqual(
            row["raw"],
            dict(
                passed=1,
                failed=1,
                not_run=1,
                interval=dict(lower=0.094531, upper=0.905469),
            ),
        )
        self.assertEqual(
            row["repaired"],
            dict(
                passed=0, failed=1, not_run=2, interval=dict(lower=0.0, upper=0.793451)
            ),
        )
        self.assertEqual(rows[("a", "y")]["raw"]["interval"], None)
        self.assertEqual(rows[("a", "y")]["raw"]["not_run"], 1)
        self.assertEqual(rows[("b", "x")]["attempted"], 0)
        self.assertIsNone(rows[("b", "x")]["raw"]["interval"])
        self.assertEqual(report["suggested_tasks"], ["b", "a"])

    def test_ties_and_permutations_are_deterministic(self):
        data = dataset()
        report = confidence.score(data)
        reordered = copy.deepcopy(data)
        reordered["tasks"].reverse()
        reordered["models"].reverse()
        reordered["samples"].reverse()
        self.assertEqual(
            confidence.inventory_digest(data["tasks"], data["models"]),
            confidence.inventory_digest(reordered["tasks"], reordered["models"]),
        )
        self.assertEqual(confidence.score(reordered), report)
        empty = dict(
            schema=data["schema"],
            tasks=["b", "a"],
            models=["x"],
            inventory=confidence.inventory_digest(["b", "a"], ["x"]),
            samples=[],
        )
        self.assertEqual(confidence.score(empty)["suggested_tasks"], ["a", "b"])

    def test_malformed_and_forged_inputs_are_refused(self):
        data = dataset()
        changes = []
        for field, value in [
            ("inventory", "sha256:" + "0" * 64),
            ("schema", "other"),
            ("tasks", ["a", "a"]),
            ("models", ["x", ""]),
            ("unexpected", True),
        ]:
            bad = copy.deepcopy(data)
            bad[field] = value
            changes.append(bad)
        for field, value in [
            ("id", "two"),
            ("task", "unknown"),
            ("model", "unknown"),
            ("status", "invented"),
            ("raw", True),
            ("repaired", "other"),
        ]:
            bad = copy.deepcopy(data)
            bad["samples"][0][field] = value
            changes.append(bad)
        for change in [
            dict(status="unavailable"),
            dict(status="refused"),
            dict(raw=None),
        ]:
            bad = copy.deepcopy(data)
            bad["samples"][0].update(change)
            changes.append(bad)
        bad = copy.deepcopy(data)
        bad["samples"][0]["extra"] = "ignored?"
        changes.append(bad)
        for bad in changes:
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                confidence.score(bad)

    def test_raw_uncertainty_breaks_count_ties(self):
        data = dataset()
        data["models"] = ["x"]
        data["inventory"] = confidence.inventory_digest(data["tasks"], data["models"])
        data["samples"] = [
            sample(
                f"{task}-{i}",
                task,
                "x",
                "answered",
                "failed" if task == "b" and i % 2 else "passed",
            )
            for task in data["tasks"]
            for i in range(10)
        ]
        self.assertEqual(confidence.score(data)["suggested_tasks"], ["b", "a"])
        data["samples"].append(sample("miss", "b", "x", "unavailable"))
        self.assertEqual(confidence.score(data)["suggested_tasks"], ["b", "a"])

    def test_replay_archived_bank_without_rewriting_failures(self):
        wire = (HERE / "results.json").read_bytes()
        inputs = confidence.archived_suite(wire)
        report = confidence.score(inputs)
        self.assertEqual(len(report["rows"]), 8)
        for row in report["rows"]:
            self.assertEqual(
                (row["attempted"], row["raw"]["failed"], row["repaired"]["passed"]),
                (1, 1, 1),
            )
        with self.assertRaises(ValueError):
            confidence.archived_suite(wire + b" ")
        inputs["samples"][0]["id"] = "different"
        changed = confidence.score(inputs)
        self.assertEqual(changed["rows"], report["rows"])
        self.assertNotEqual(changed["input"], report["input"])

    def test_ambiguous_json_is_refused(self):
        for wire in [b'{"samples":[],"samples":[]}', b'{"value":NaN}', b"\xff"]:
            with self.assertRaises(ValueError):
                confidence._decode(wire)

    def test_cli_replay_and_output_limit(self):
        wire = json.dumps(dataset()).encode()
        with tempfile.TemporaryDirectory(dir=HERE) as work:
            receipt = Path(work) / "report.json"

            def run(*args):
                return subprocess.run(
                    [
                        sys.executable,
                        "-ISB",
                        str(HERE / "confidence.py"),
                        *map(str, args),
                    ],
                    input=wire,
                    capture_output=True,
                    timeout=30,
                )

            first = run()
            self.assertEqual(first.returncode, 0, first.stderr)
            receipt.write_bytes(first.stdout)
            replay = run("--verify", receipt)
            self.assertEqual(replay.returncode, 0, replay.stderr)
            self.assertEqual(replay.stdout, first.stdout)
            for args in [("--max-bytes", "1"), ("--verify", receipt)]:
                if args[0] == "--verify":
                    receipt.write_bytes(first.stdout + b" ")
                refused = run(*args)
                self.assertEqual(refused.returncode, 2)
                self.assertEqual(refused.stdout, b"")


if __name__ == "__main__":
    unittest.main()
