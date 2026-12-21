"""Packing limits, witness safety and opt-in real compiler replay."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

Z3 = importlib.util.find_spec("z3") is not None
SPX = os.environ.get("SPX")
if Z3:
    import z3
    import pair_coverage
    import pair_trials as pair


@unittest.skipUnless(Z3, "requires z3")
class Packed(unittest.TestCase):
    def plan(self, args, pre=(), **kw):
        terms = SimpleNamespace(args=args, pre=pre)
        with patch.object(pair.body_terms, "lower", return_value=terms):
            return pair.plan({}, packed=True, **kw)

    def test_strength_order_bounds_and_reachability(self):
        flags = z3.Bools("a b c d")
        previous = pair.targets(flags)
        for strength, count, executions in ((3, 65, 8), (4, 81, 16)):
            row = self.plan(flags, strength=strength)
            self.assertEqual(row["status"], "sampled")
            self.assertEqual(len(row["samples"]), executions)
            self.assertEqual(row["packing"]["covered"], count)
            current = [t["target"] for t in row["targets"]]
            self.assertEqual(current[: len(previous)], previous)
            self.assertEqual(len(current), count)
            previous = current
        self.assertEqual(previous[-1], [[i, True] for i in range(4)])
        corr = self.plan(
            flags[:3], [(flags[0] == flags[1], z3.BoolVal(True))], strength=3
        )
        triples = [t for t in corr["targets"] if len(t["target"]) == 3]
        self.assertEqual(sum(t["status"] == "unreachable" for t in triples), 4)
        self.assertTrue(all(t["queried"] == (not t["covered_by"]) for t in triples))
        large = self.plan(z3.BitVecs("i j k l", 64), strength=4)
        self.assertEqual(len(large["targets"]), 1296)
        self.assertEqual(large["status"], "incomplete")
        self.assertEqual(len(large["samples"]), 16)
        self.assertEqual(large["packing"]["solver_queries"], 0)
        for strength in (1, 5, True, 3.0):
            with self.assertRaises(ValueError):
                self.plan(flags, strength=strength)
        with self.assertRaises(ValueError):
            pair.plan({}, strength=3)

    def test_independent_higher_order_accounting(self):
        for strength, hits in ((3, [1, 20, 96, 64]), (4, [1, 20, 96, 64, 16])):
            row = self.plan(z3.BitVecs("i j k l", 64), strength=strength)
            row["trials"] = [
                dict(arguments=sample, outcome=dict(kind="returned"))
                for sample in row.pop("samples")
            ]
            self.assertEqual(
                pair_coverage.summarize(row, strength)["hits_by_size"], hits
            )
            entries = row["targets"]
            entries[-1], entries[-2] = entries[-2], entries[-1]
            with self.assertRaisesRegex(ValueError, "inventory"):
                pair_coverage.summarize(row, strength)
            entries[-1], entries[-2] = entries[-2], entries[-1]
            row["packing"]["solver_queries"] = False
            with self.assertRaisesRegex(ValueError, "accounting"):
                pair_coverage.summarize(row, strength)
            row["packing"]["solver_queries"] = 0
            entries[-1]["covered_by"].append(999)
            with self.assertRaisesRegex(ValueError, "coverage"):
                pair_coverage.summarize(row, strength)

    def test_tight_unconstrained_bound_and_correlated(self):
        args = [z3.BitVec(f"x{i}", 64) for i in range(4)]
        for correlated in (False, True):
            pre = [(args[0] == args[1], z3.BoolVal(True))] if correlated else []
            packed = self.plan(args, pre)
            self.assertEqual(packed, self.plan(args, pre))
            self.assertEqual(packed["status"], "incomplete")
            self.assertEqual(packed["packing"]["tested"], 625)
            self.assertEqual(packed["packing"]["solver_queries"], 0)
            self.assertEqual(len(packed["samples"]), 16)
            if correlated:
                self.assertTrue(all(x == y for x, y, _, _ in packed["samples"]))
            packed["trials"] = [
                dict(arguments=sample, outcome=dict(kind="returned"))
                for sample in packed.pop("samples")
            ]
            result = pair_coverage.summarize(packed)
            expected = 106 if correlated else 117
            self.assertEqual(result["covered"], expected)
            self.assertEqual(result["pair_hits"], expected - 21)
            self.assertEqual(result["gaps"], 171 - expected)
            packed["targets"][0]["covered_by"].pop()
            with self.assertRaisesRegex(ValueError, "coverage"):
                pair_coverage.summarize(packed)

    def test_interior_and_unsafe_candidates(self):
        x = z3.BitVec("x", 64)
        # One legal interior input. No boundary tuple proves a target impossible.
        p = self.plan([x], [(x == 42, x != 0)])
        self.assertEqual(p["samples"], [["42"]])
        self.assertEqual(p["packing"]["accepted"], 0)
        self.assertEqual(p["packing"]["solver_queries"], 6)
        self.assertEqual(p["targets"][0]["status"], "sampled")
        self.assertTrue(all(t["status"] == "unreachable" for t in p["targets"][1:]))
        p = self.plan([x], [(z3.BoolVal(True), x != 0)])
        self.assertNotIn(["0"], p["samples"])
        self.assertEqual(p["targets"][3]["status"], "unreachable")
        with patch.object(pair.body_proof, "_check", return_value=("sat", ["0"])):
            with self.assertRaisesRegex(ValueError, "unconfirmed"):
                self.plan([x], [(z3.BoolVal(True), x != 0)])

    def test_limits_unknown_and_incidental_coverage(self):
        x, y = z3.BitVecs("x y", 64)
        with patch.object(
            pair.body_proof,
            "_check",
            side_effect=[("unknown", None), ("sat", [str(pair.BOUNDARIES[0]), "42"])],
        ):
            p = self.plan([x, y], [(y == 42, z3.BoolVal(True))], query_limit=2)
        self.assertEqual(p["packing"]["solver_queries"], 2)
        self.assertEqual(p["targets"][0]["status"], "unknown")
        self.assertEqual(p["targets"][0]["covered_by"], [0])
        self.assertEqual(p["targets"][2]["status"], "unattempted")
        self.assertEqual(p["status"], "incomplete")
        with self.assertRaises(ValueError):
            self.plan([x], sample_limit=17)

    def test_mixed_empty_and_zero(self):
        a, b = z3.Bools("a b")
        x = z3.BitVec("x", 64)
        p = self.plan([x, a, b])
        self.assertEqual(p["status"], "sampled")
        self.assertTrue(all(t["covered_by"] for t in p["targets"]))
        self.assertEqual(p["parameters"], ["i64", "bool", "bool"])
        self.assertEqual(self.plan([])["samples"], [[]])
        self.assertEqual(
            self.plan([], [(z3.BoolVal(False), z3.BoolVal(True))])["status"], "empty"
        )

    def test_compact_index_and_budget(self):
        p = self.plan([z3.Bool("x")], sample_limit=1)
        p["trials"] = [dict(arguments=v) for v in p.pop("samples")]
        doc = dict(
            schema="semaprax.packed-pair-trials.v1",
            status=p["status"],
            rows=[dict(id="f", **p)],
        )
        data = pair.render(doc, True, 4096, None)
        short = json.loads(data)
        self.assertEqual(short["rows"][0]["gaps"], [[2, "unattempted"]])
        self.assertEqual(short["rows"][0]["packing"]["covered"], 2)
        self.assertEqual(short["receipt"], pair.review.digest(pair.review.encode(doc)))
        self.assertEqual(data, pair.render(doc, True, len(data), None))
        with self.assertRaises(ValueError):
            pair.render(doc, True, len(data) - 1, None)


@unittest.skipUnless(SPX and Path(SPX).is_absolute() and Z3, "requires SPX and z3")
class PackedLive(unittest.TestCase):
    def test_hidden_three_way_failure_and_policy_replay(self):
        text = """module demo;
@id("demo.f") fn f(a: bool, b: bool, c: bool) -> i64
    ensures result == 0
{
    if !a && b && c { 1 } else { 0 }
}
@id("app.main") fn main() -> i64 { 0 }
"""
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            source = root / "probe.spx"
            source.write_text(text)
            compiler = Path(SPX)
            ordinary = pair.generate(compiler, source, root, packed=True)
            self.assertEqual(ordinary["status"], "sampled")
            full = pair.generate(compiler, source, root, packed=True, strength=3)
            self.assertEqual(full["schema"], "semaprax.packed-interaction-trials.v1")
            self.assertEqual(full["status"], "failure")
            row = next(r for r in full["rows"] if r["id"] == "demo.f")
            self.assertEqual(row["packing"]["covered"], 27)
            self.assertEqual(
                [
                    t["arguments"]
                    for t in row["trials"]
                    if t["outcome"]["kind"] != "returned"
                ],
                [["false", "true", "true"]],
            )
            receipt = pair.review.encode(full)
            short = json.loads(pair.render(full, True, 4096, receipt))
            self.assertEqual(short["strength"], 3)
            self.assertEqual(short["receipt"], pair.review.digest(receipt))
            with self.assertRaisesRegex(ValueError, "stale"):
                pair.render(ordinary, True, 4096, receipt)
            self.assertEqual(source.read_text(), text)

    def test_strategy_replay_and_refusal(self):
        text = """module demo;
@id("demo.f") fn f(x: bool, y: bool) -> i64 requires x == y ensures result == 0 { 0 }
@id("app.main") fn main() -> i64 ensures result == 0 { 0 }
"""
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            source, receipt = root / "probe.spx", root / "receipt.json"
            source.write_text(text)

            def run(*extra):
                return subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        pair.__file__,
                        "--compiler",
                        SPX,
                        "--source",
                        source,
                        "--scratch",
                        root,
                        *extra,
                    ],
                    capture_output=True,
                    timeout=180,
                )

            first = run("--packed")
            self.assertEqual(first.returncode, 0, first.stderr)
            doc = json.loads(first.stdout)
            self.assertEqual(doc["schema"], "semaprax.packed-pair-trials.v1")
            row = next(r for r in doc["rows"] if r["id"] == "demo.f")
            self.assertEqual(len(row["trials"]), 2)
            self.assertEqual(row["packing"]["covered"], 7)
            receipt.write_bytes(first.stdout)
            check = run("--packed", "--compact", "--verify", receipt)
            self.assertEqual(check.returncode, 0, check.stderr)
            self.assertEqual(
                json.loads(check.stdout)["receipt"], pair.review.digest(first.stdout)
            )
            wrong = run("--verify", receipt)
            self.assertEqual((wrong.returncode, wrong.stdout), (2, b""))
