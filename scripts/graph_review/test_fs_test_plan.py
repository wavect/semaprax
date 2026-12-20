"""Checked filesystem test planning and replay controls."""

import itertools
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import fs_test_plan as plan
import review
from test_capability_paths import SOURCE, fixture
from test_review import function, graph


def example():
    data = fixture()
    for node in data["nodes"]:
        node["return_type_id"] = "bool"
    return data


def run(data, policy, budget=1):
    return plan.project(
        review.encode(data), b"source", "compiler", review.encode(policy), budget
    )


class Planning(unittest.TestCase):
    def test_shortest_cycle_and_unreachable(self):
        row = run(example(), {"a": ["fs.read"]})
        self.assertEqual(
            row["roots"]["a"]["parent"], {"a": None, "b": "a", "c": "a", "d": "b"}
        )
        self.assertEqual(
            [s["state"] for s in row["sites"]], ["selected", "unreachable"]
        )
        self.assertFalse(row["summary"]["all_sites_planned"])

    def test_over_policy_root_contributes_nothing_even_for_allowed_site(self):
        data = example()
        root = data["nodes"][0]
        root["calls"].append("unused")
        root["body"]["children"].append(dict(kind="call", callee="unused"))
        row = run(data, {"a": ["fs.read"], "d": ["fs.read"]}, budget=0)
        self.assertEqual(row["roots"]["a"]["excess"], ["fs.write"])
        self.assertEqual(row["summary"]["selected"], [])
        self.assertEqual([s["state"] for s in row["sites"]], ["budget", "policy"])
        row = run(data, {"a": ["fs.read"]})
        self.assertEqual(row["summary"]["by_state"]["policy"], 2)

    def test_stricter_declaration_than_sites(self):
        data = example()
        data["nodes"][1]["effects"] = ["fs.write"]
        row = run(data, {"a": ["fs.read"]})
        self.assertEqual(row["roots"]["a"]["required"], ["fs.read", "fs.write"])
        self.assertEqual(row["summary"]["eligible"], 0)

    def test_empty_never_reports_complete(self):
        row = run(example(), {})
        self.assertEqual(row["summary"]["by_state"]["unreachable"], 2)
        pure = function("pure")
        pure["return_type_id"] = "bool"
        row = run(dict(graph(pure), permits=[]), {"pure": []})
        self.assertEqual(row["summary"]["sites"], 0)
        self.assertFalse(row["summary"]["all_sites_planned"])

    def test_same_operation_in_two_expressions(self):
        data = example()
        data["nodes"][3]["body"]["extra"] = dict(
            data["nodes"][3]["body"]["host"], id="read2"
        )
        facts = data["filesystem"]["calls"]
        facts.append(dict(facts[0], expression="read2"))
        row = run(data, {"d": ["fs.read"], "unused": ["fs.write"]})
        self.assertEqual(row["summary"]["selected"], ["d"])
        self.assertEqual(row["summary"]["by_state"]["selected"], 2)
        self.assertEqual(row["summary"]["by_state"]["budget"], 1)

    def test_ambiguity_and_policy(self):
        for raw in [
            b'{"a":[],"a":[]}',
            b'{"a":["fs.read","fs.read"]}',
            b'{"a":["read"]}',
            b'{"unknown":[]}',
            b'{"a":[NaN]}',
        ]:
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                plan.project(review.encode(example()), b"", "compiler", raw, 1)
        for key, value in (
            ("persistent", False),
            ("return_type_id", "i64"),
            ("params", [{}]),
            ("effects", ["network"]),
        ):
            data = example()
            data["nodes"][0][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                run(data, {"a": ["fs.read"]})
        data = example()
        data["filesystem"]["calls"][0]["expression"] = "stale"
        with self.assertRaisesRegex(ValueError, "facts mismatch"):
            run(data, {})

    def test_bounds(self):
        for budget in (-1, True, 17):
            with self.assertRaisesRegex(ValueError, "invalid root budget"):
                run(example(), {}, budget)
        with self.assertRaisesRegex(ValueError, "too many candidates"):
            run(example(), {str(i): [] for i in range(17)})
        with (
            patch.object(plan, "MAX_WORK", 2),
            self.assertRaisesRegex(ValueError, "traversal"),
        ):
            run(example(), {"a": []})

    def test_permission_then_count_then_name(self):
        self.assertEqual(
            plan.choose({"a": (1, 2), "c": (1, 1), "b": (1, 1)}, 1), (["b"], 1)
        )
        self.assertEqual(
            plan.choose({"a": (1, 1), "b": (2, 1), "z": (3, 2)}, 2), (["z"], 2)
        )
        # Greedy largest first would cover only five of these six sites.
        self.assertEqual(
            plan.choose({"a": (15, 2), "b": (19, 2), "c": (44, 2)}, 2), (["b", "c"], 4)
        )

    def test_exhaustive_three_by_three(self):
        names = ("x", "y", "z")
        costs = dict(x=2, y=1, z=1)
        for masks in itertools.product(range(8), repeat=3):
            sets = {
                n: {i for i in range(3) if m & (1 << i)}
                for n, m in zip(names, masks, strict=True)
            }

            def score(group):
                return (
                    -len(set().union(*(sets[n] for n in group))),
                    sum(costs[n] for n in group),
                    len(group),
                    group,
                )

            rows = {n: (m, costs[n]) for n, m in zip(names, masks, strict=True)}
            options = []
            for budget in range(4):
                options.extend(itertools.combinations(names, budget))
                expected = min(options, key=score)
                self.assertEqual(
                    plan.choose(rows, budget), (list(expected), score(expected)[1])
                )

    def test_maximum_root_and_site_dimensions(self):
        rows = {str(i): (1 << (4095 - i), 1) for i in range(16)}
        self.assertEqual(plan.choose(rows, 16), (sorted(rows), 16))

    def test_snapshot_and_input_drift(self):
        with tempfile.TemporaryDirectory() as name:
            folder = Path(name)
            source, policy = folder / "test.spx", folder / "policy"
            source.write_bytes(b"source")
            policy.write_bytes(b"{}")
            row = (review.encode(example()), "compiler")
            with patch.object(
                review, "compile_snapshot", side_effect=[row, (b"new", "compiler")]
            ):
                with self.assertRaisesRegex(ValueError, "graph drift"):
                    plan.generate(source, source, policy, folder, 1)

            def change(*args):
                policy.write_bytes(b"{}\n")
                return row

            with patch.object(review, "compile_snapshot", side_effect=change):
                with self.assertRaisesRegex(ValueError, "input drift"):
                    plan.generate(source, source, policy, folder, 1)


@unittest.skipUnless(
    os.getenv("SPX") and os.getenv("TMPDIR"), "requires SPX and SSD TMPDIR"
)
class Live(unittest.TestCase):
    def test_cli_and_compact_replay(self):
        with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as name:
            folder = Path(name)
            source, policy, saved = (
                folder / f for f in ("sample.spx", "roots.json", "receipt")
            )
            source.write_text(SOURCE)
            policy.write_text(
                '{"filesystem.run":["fs.read","fs.write"],"filesystem.leaf":["fs.read"]}'
            )
            cmd = [
                sys.executable,
                "-I",
                "-B",
                plan.__file__,
                "--compiler",
                os.environ["SPX"],
                "--source",
                source,
                "--policy",
                policy,
                "--scratch",
                folder,
                "--budget",
                "1",
            ]

            def cli(status, *args):
                proc = subprocess.run([*cmd, *args], capture_output=True, timeout=90)
                self.assertEqual(proc.returncode, status, proc.stderr)
                if status == 1:
                    self.assertEqual(proc.stdout, b"")
                return proc.stdout

            full = cli(0)
            report = json.loads(full)
            self.assertEqual(report["roots"]["filesystem.leaf"]["excess"], ["fs.write"])
            self.assertEqual(report["summary"]["selected"], ["filesystem.run"])
            self.assertEqual(report["summary"]["by_state"]["selected"], 2)
            compact = cli(0, "--compact")
            self.assertEqual(json.loads(compact)["full"], review.digest(full))
            self.assertLess(len(compact), len(full))
            saved.write_bytes(compact)
            self.assertEqual(cli(0, "--compact", "--verify", saved), compact)
            source.write_text(SOURCE + "\n")
            cli(1, "--compact", "--verify", saved)
            source.write_text(SOURCE)
            cli(1, "--verify", saved)
            saved.write_bytes(full)
            self.assertEqual(cli(0, "--verify", saved), full)
            saved.write_bytes(compact)
            cli(1, "--compact", "--max-bytes", str(len(compact) - 1))
            policy.write_bytes(policy.read_bytes() + b"\n")
            cli(1, "--compact", "--verify", saved)
            policy.write_bytes(b"{}")
            self.assertFalse(json.loads(cli(4))["summary"]["all_sites_planned"])
            self.assertEqual(set(folder.iterdir()), {source, policy, saved})
            self.assertEqual(source.read_text(), SOURCE)
