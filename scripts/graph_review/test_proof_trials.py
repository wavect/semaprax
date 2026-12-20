"""Opt-in real-compiler checks for generated contract trials."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SPX = os.environ.get("SPX")
CLI = Path(__file__).with_name("proof_trials.py").resolve()
Z3 = importlib.util.find_spec("z3") is not None


@unittest.skipUnless(SPX and Path(SPX).is_absolute() and Z3, "requires SPX and z3")
class ProofTrials(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name).resolve()
        self.source = self.root / "input.spx"

    def run_cli(self, text, *extra):
        self.source.write_text(
            text + '\n@id("zz.main") fn main() -> i64 ensures result == 0 { 0 }\n'
        )
        return subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                str(CLI),
                "--compiler",
                SPX,
                "--source",
                str(self.source),
                "--scratch",
                str(self.root),
                *map(str, extra),
            ],
            capture_output=True,
            timeout=120,
        )

    def test_valid_inputs_and_replay(self):
        text = """module demo;
@id("demo.f")
fn f(x: i64, y: i64) -> i64
    requires x >= 0
    requires y == x
    ensures result == x
{
    x
}
"""
        proc = self.run_cli(text)
        self.assertEqual(proc.returncode, 0, proc.stderr)
        report = json.loads(proc.stdout)
        row = report["rows"][0]
        self.assertTrue(row["trials"])
        for trial in row["trials"]:
            x, y = map(int, trial["arguments"])
            self.assertGreaterEqual(x, 0)
            self.assertEqual(x, y)
            self.assertEqual(trial["proof_status"], "proved")
            self.assertEqual(trial["outcome"]["kind"], "returned")
        prior = self.root / "receipt.json"
        prior.write_bytes(proc.stdout)
        replay = self.run_cli(text, "--verify", prior)
        self.assertEqual(replay.stdout, proc.stdout)
        self.assertEqual(replay.returncode, 0)
        stale = self.run_cli(text.replace("x >= 0", "x > 0"), "--verify", prior)
        self.assertEqual(stale.returncode, 2)
        self.assertEqual(stale.stdout, b"")

    def test_empty_and_failure(self):
        template = """module demo;
@id("demo.f")
fn f(x: i64) -> i64
    requires %s
    ensures result == x
{
    0
}
"""
        empty = self.run_cli(template % "x < 0 && x > 0")
        self.assertEqual(empty.returncode, 4, empty.stderr)
        self.assertEqual(json.loads(empty.stdout)["rows"][0]["status"], "empty")
        failed = self.run_cli(template % "x == 1")
        self.assertEqual(failed.returncode, 3, failed.stderr)
        self.assertEqual(json.loads(failed.stdout)["rows"][0]["status"], "failure")

    def test_unsupported_body_is_not_a_pass(self):
        text = """module demo;
@id("demo.helper")
fn helper(x: i64) -> i64
    ensures result == x
{
    x
}
@id("demo.f")
fn f(x: i64) -> i64
    ensures result == x
{
    helper(x)
}
"""
        proc = self.run_cli(text)
        self.assertEqual(proc.returncode, 4, proc.stderr)
        rows = {r["id"]: r for r in json.loads(proc.stdout)["rows"]}
        self.assertEqual(rows["demo.f"]["status"], "unsupported")
        self.assertEqual(rows["demo.f"]["trials"], [])
        self.assertEqual(rows["demo.helper"]["status"], "generated")

    def test_integer_and_boolean_boundaries(self):
        text = """module demo;
@id("demo.f") fn f(x: i64, flag: bool) -> i64 ensures result == x {
    if flag { x } else { x }
}
"""
        proc = self.run_cli(text)
        self.assertEqual(proc.returncode, 0, proc.stderr)
        trials = json.loads(proc.stdout)["rows"][0]["trials"]
        self.assertTrue(
            {-(1 << 63), -1, 0, 1, (1 << 63) - 1}
            <= {int(t["arguments"][0]) for t in trials}
        )
        self.assertEqual({t["arguments"][1] for t in trials}, {"true", "false"})
        refused = self.run_cli(text, "--max-bytes", 1)
        self.assertEqual(refused.returncode, 2)
        self.assertEqual(refused.stdout, b"")
