"""Contract coverage, paired snapshot isolation and checked Vec traversal."""

import copy
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import policy
import review
from test_review import function, graph

SPX = os.getenv("SPX")
HERE = Path(__file__).resolve().parent
PORTS = HERE.parents[1] / "benchmarks/cross-language-v1/kodo/collections_spx"


def clause(value):
    return dict(
        id="post", kind="bool", type_id="bool", ownership_mode="value", value=value
    )


def report(*nodes, rule="any"):
    return policy.snapshot(
        review.encode(graph(*nodes)), b"source", "compiler", "root", rule
    )


class Coverage(unittest.TestCase):
    def test_budget_and_utf8_prefix(self):
        names = [f"é😀{i}" for i in range(10)]
        snap = report(function("root", *names), *(function(n) for n in names))
        wire = review.encode(dict(current=snap, root="root", policy="any"))
        complete = policy.brief(wire, 4096)
        self.assertEqual(json.loads(complete)["omitted"], 0)
        self.assertEqual(
            json.loads(policy.brief(wire, len(complete) - 1))["omitted"], 1
        )
        for budget in [0, -1, 50, review.MAX_REPORT + 1]:
            with self.assertRaises(ValueError):
                policy.brief(wire, budget)
        for budget in range(320, len(complete) + 1, 13):
            result = policy.brief(wire, budget)
            self.assertLessEqual(len(result), budget)
            doc = json.loads(result)
            self.assertEqual(doc["receipt"], review.digest(wire))
            self.assertEqual(doc["violations"], 11)
            self.assertEqual(doc["omitted"] + len(doc["findings"]), 11)
            self.assertEqual(
                doc["findings"],
                json.loads(complete)["findings"][: len(doc["findings"])],
            )

    def test_scoped_presence_and_literal_policy(self):
        leaf = function("leaf", "root")
        entry = function("root", "leaf")
        entry["requires_graph"] = [clause(True)]
        leaf["ensures_graph"] = [clause(False)]
        self.assertEqual(report(entry, leaf, function("outside"))["covered"], 2)
        self.assertEqual(report(entry, leaf, rule="ensures")["violations"], ["root"])
        snap = report(entry, leaf, rule="nonliteral-ensures")
        self.assertEqual(snap["violations"], ["leaf", "root"])
        self.assertEqual(snap["functions"]["leaf"]["path"], ["root", "leaf"])
        with self.assertRaises(ValueError):
            report(entry, dict(leaf, persistent=False))
        with self.assertRaises(ValueError):
            report(entry, leaf, rule="trusted")

    def test_clause_replacement_effects_paths_and_renamed_identity(self):
        entry = function("root", "old", "leaf")
        leaf = function("leaf")
        leaf["ensures_graph"] = [clause(True)]
        prior = report(entry, leaf, function("old"))
        current = report(
            function("root", "new"),
            function("new", "leaf"),
            dict(leaf, ensures_graph=[clause(False)], effects=["log"]),
        )
        changes = policy.compare(prior, current)
        self.assertEqual(changes["added"], ["new"])
        self.assertEqual(changes["removed"], ["old"])
        self.assertEqual(changes["newly_uncovered"], ["new"])
        self.assertEqual(changes["newly_covered"], [])
        changed = changes["changed"]["leaf"]
        self.assertEqual(changed["fields"], ["path", "clause_digest", "effects"])
        self.assertEqual(changed["added_effects"], ["log"])
        self.assertEqual(policy.compare(current, current)["changed"], {})

    def test_drift_at_either_snapshot_refuses(self):
        data = review.encode(graph(function("root")))
        with tempfile.TemporaryDirectory() as work:
            a, b = Path(work) / "old", Path(work) / "new"
            for drift in [a, b, None]:
                a.write_bytes(b"a")
                b.write_bytes(b"b")

                def compile_one(_, source):
                    if source == b"b" and drift:
                        drift.write_bytes(b"changed")
                    return data, "compiler" if drift else source.decode()

                with (
                    patch.object(review, "compile_snapshot", compile_one),
                    self.assertRaises(ValueError),
                ):
                    policy.generate("compiler", b, "root", "any", a)


@unittest.skipUnless(SPX, "set SPX for compiler replay")
class LiveCoverage(unittest.TestCase):
    def test_all_collection_ports(self):
        for i in range(11, 21):
            source = PORTS / f"v{i:03d}.spx"
            wire = review.generate(Path(SPX), source, "app.main")
            rows = json.loads(wire)["functions"]
            self.assertEqual(len(rows), 2)
            self.assertEqual(rows[1]["path"], ["app.main", rows[1]["id"]])
            if i == 16:
                self.assertNotIn("builtins", rows[0])
            else:
                self.assertIn("core.vec.push", rows[0]["builtins"])
                self.assertIn("core.vec.with-capacity", rows[0]["calls"])

    def test_nested_division_and_bad_edges(self):
        source = b"""module demo;
@id("demo.divide")
fn divide(x: i64) -> i64 {
    let v = vec_of<i64>(10 / x);
    vec_get<i64>(v, 0usize)
}
@id("app.main")
fn main() -> i64 { divide(1) }
"""
        data, _ = review.compile_snapshot(Path(SPX), source)
        original = json.loads(data)
        rows = review.inventory(original, "app.main")
        self.assertEqual([x["op"] for x in rows[1]["divisors"]], ["/"])
        for mutation in (
            "count",
            "edge",
            "unknown",
            "callee",
            "base",
            "shadow",
            "statement",
        ):
            g = copy.deepcopy(original)
            n = next(n for n in g["nodes"] if n.get("id") == "demo.divide")
            v = n["body"]["statements"][0]["value"]
            if mutation == "count":
                v["count"] = True
            elif mutation == "edge":
                n["calls"].remove("core.vec.push")
            elif mutation == "unknown":
                v["tail"]["kind"] = "new"
            elif mutation == "base":
                g["base_schema"] = "semaprax.graph.v23x"
            elif mutation == "shadow":
                g["nodes"].append(function("core.vec.push"))
            elif mutation == "statement":
                v["statements"][0]["kind"] = "assign"
            else:
                v["statements"][0]["value"]["callee"] = "core.vec.unknown"
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                review.inventory(g, "app.main")

    def test_cli_status_pair_replay_and_same_count_clause_edit(self):
        source = """module demo;
@id("app.main")
fn main() -> i64 ensures result >= 0 { 0 }
"""
        with tempfile.TemporaryDirectory() as work:
            a, b, receipt = [Path(work) / s for s in ("a.spx", "b.spx", "result")]
            a.write_text(source)
            b.write_text(source + "\n")

            def run(expected, *extra):
                out = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        HERE / "policy.py",
                        b,
                        "--compiler",
                        SPX,
                        "--root",
                        "app.main",
                        "--before",
                        a,
                        "--require",
                        "nonliteral-ensures",
                        *extra,
                    ],
                    capture_output=True,
                    timeout=60,
                )
                self.assertEqual(out.returncode, expected, out.stderr)
                return out.stdout

            self.assertEqual(json.loads(run(0))["changes"]["changed"], {})
            b.write_text(source.replace(">=", "=="))
            wire = run(0)
            self.assertEqual(
                json.loads(wire)["changes"]["changed"]["app.main"]["fields"],
                ["clause_digest"],
            )
            receipt.write_bytes(wire)
            self.assertEqual(run(0, "--verify", receipt), wire)
            b.write_text(source.replace("result >= 0", "true"))
            self.assertEqual(run(1, "--verify", receipt), b"")
            failure = run(3)
            self.assertEqual(
                json.loads(failure)["changes"]["newly_uncovered"], ["app.main"]
            )
            receipt.write_bytes(failure)
            self.assertEqual(run(3, "--verify", receipt), failure)
            brief = run(3, "--verify", receipt, "--max-bytes", "512")
            self.assertEqual(json.loads(brief)["receipt"], review.digest(failure))
            self.assertEqual(json.loads(brief)["newly_uncovered"], 1)
            receipt.write_bytes(brief)
            self.assertEqual(run(1, "--verify", receipt, "--max-bytes", "512"), b"")
            receipt.write_bytes(failure)
            a.write_text(source + "// changed\n")
            self.assertEqual(run(1, "--verify", receipt), b"")
