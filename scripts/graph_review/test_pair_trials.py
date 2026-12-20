"""Boundary pair accounting and opt-in real compiler replay."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

Z3 = importlib.util.find_spec("z3") is not None
if Z3:
    import z3
    import pair_trials as pair

SPX = os.environ.get("SPX")


@unittest.skipUnless(Z3, "requires z3")
class PairAccounting(unittest.TestCase):
    def test_unknown_and_budget_are_distinct(self):
        class Terms:
            args = [z3.Bool("a")]
            pre = []

        with (
            patch.object(pair.body_terms, "lower", return_value=Terms()),
            patch.object(pair.body_proof, "_check", return_value=("unknown", None)),
        ):
            result = pair.plan({}, query_limit=1)
        self.assertEqual(
            [x["status"] for x in result["targets"]],
            ["unknown", "unattempted", "unattempted"],
        )
        self.assertEqual(result["status"], "incomplete")
        report = {
            "status": "incomplete",
            "rows": [
                {
                    "id": "f",
                    **{k: v for k, v in result.items() if k != "samples"},
                    "trials": [],
                }
            ],
        }
        compact = json.loads(pair.render(report, True, 100000, None))
        self.assertEqual(compact["rows"][0]["gaps"], result["targets"])
        with self.assertRaises(ValueError):
            pair.render(report, True, 1, None)
        with self.assertRaises(ValueError):
            pair.render(report, True, 100000, b"stale")

    def test_incidental_coverage_and_invalid_witness(self):
        class Terms:
            args = [z3.Bool("flag")]
            pre = []

        with (
            patch.object(pair.body_terms, "lower", return_value=Terms()),
            patch.object(pair.body_proof, "_check", return_value=("sat", ["false"])),
        ):
            result = pair.plan({}, query_limit=1)
        self.assertEqual(result["targets"][1]["status"], "unattempted")
        self.assertEqual(result["targets"][1]["covered_by"], [0])
        self.assertEqual(result["targets"][2]["covered_by"], [])
        report = {
            "status": "incomplete",
            "rows": [
                {
                    "id": "f",
                    **{k: v for k, v in result.items() if k != "samples"},
                    "trials": [{"arguments": ["false"]}],
                }
            ],
        }
        compact = json.loads(pair.render(report, True, 100000, None))
        self.assertEqual(compact["rows"][0]["gaps"], [result["targets"][2]])
        with (
            patch.object(pair.body_terms, "lower", return_value=Terms()),
            patch.object(pair.body_proof, "_check", return_value=("sat", ["invalid"])),
        ):
            with self.assertRaises(ValueError):
                pair.plan({})


@unittest.skipUnless(SPX and Path(SPX).is_absolute() and Z3, "requires SPX and z3")
class PairLive(unittest.TestCase):
    def test_pairs_unreachable_replay_and_gap(self):
        text = """module demo;
@id("demo.f") fn f(x: bool, y: bool) -> i64
    requires x == y
    ensures result == 0
{ 0 }
@id("zz.main") fn main() -> i64 ensures result == 0 { 0 }
"""
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            source, receipt = root / "input.spx", root / "receipt.json"
            source.write_text(text)
            cmd = [
                sys.executable,
                "-I",
                "-B",
                str(Path(pair.__file__)),
                "--compiler",
                SPX,
                "--source",
                str(source),
                "--scratch",
                str(root),
            ]
            run = subprocess.run(cmd, capture_output=True, timeout=180)
            self.assertEqual(run.returncode, 0, run.stderr)
            doc = json.loads(run.stdout)
            row = next(r for r in doc["rows"] if r["id"] == "demo.f")
            pairrows = [r for r in row["targets"] if len(r["target"]) == 2]
            self.assertEqual(
                [r["status"] for r in pairrows],
                ["sampled", "unreachable", "unreachable", "sampled"],
            )
            self.assertTrue(
                all(t["outcome"]["kind"] == "returned" for t in row["trials"])
            )
            receipt.write_bytes(run.stdout)
            replay = subprocess.run(
                cmd + ["--verify", str(receipt)], capture_output=True, timeout=180
            )
            self.assertEqual(replay.stdout, run.stdout)
            source.write_text(text.replace("x == y", "x != y"))
            stale = subprocess.run(
                cmd + ["--verify", str(receipt)], capture_output=True, timeout=180
            )
            self.assertEqual(stale.returncode, 2)
            self.assertEqual(stale.stdout, b"")


@unittest.skipUnless(Z3, "requires z3")
class MoreBoundaryControls(unittest.TestCase):
    def test_domain_and_single_parameter(self):
        class Terms:
            args = []
            pre = []

        with patch.object(pair.body_terms, "lower", return_value=Terms()):
            p = pair.plan({})
            self.assertEqual(p["samples"], [[]])
            self.assertEqual(
                p["targets"],
                [dict(target=[], status="sampled", sample=0, covered_by=[0])],
            )
            x = z3.BitVec("x", 64)
            Terms.args = [x]
            Terms.pre = [(x > 0, z3.BoolVal(True))]
            p = pair.plan({})
            self.assertEqual(
                [r["status"] for r in p["targets"]],
                [
                    "sampled",
                    "unreachable",
                    "unreachable",
                    "unreachable",
                    "sampled",
                    "sampled",
                ],
            )
            Terms.pre = [(z3.BoolVal(False), z3.BoolVal(True))]
            self.assertEqual(pair.plan({})["status"], "empty")
            Terms.args = [x] * 5
            self.assertEqual(pair.plan({})["status"], "unsupported")

    def test_sample_cap_exposes_uncovered_pairs(self):
        class Terms:
            args = [z3.BitVec("x", 64), z3.BitVec("y", 64)]
            pre = []

        with patch.object(pair.body_terms, "lower", return_value=Terms()):
            result = pair.plan({})
        self.assertEqual((len(result["targets"]), len(result["samples"])), (36, 16))
        self.assertEqual(result["status"], "incomplete")
        missing = [r for r in result["targets"] if not r["covered_by"]]
        self.assertTrue(missing)
        self.assertTrue(all(r["status"] == "unattempted" for r in missing))
