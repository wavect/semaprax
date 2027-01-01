"""Opt-in live scalar-result uniqueness checks."""

import importlib.util
import json
import os
import subprocess
import sys
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import verify_contracts as verify

HERE = Path(__file__).resolve().parent
COUNTDOWN = """module rank;
@id("rank.down")
fn down(n: i64, payload: i64) -> i64
    requires n >= 0
    ensures result == payload
{
    if n == 0 { payload } else { down(n - 1, payload) }
}
@id("app.main")
fn main() -> i64 ensures result == 7 { down(3, 7) }
"""


@unittest.skipUnless(
    os.environ.get("SPX") and importlib.util.find_spec("z3"), "SPX and Z3 required"
)
class LiveScalarUnique(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.path = Path(work.name).resolve() / "scalar.spx"
        self.compiler = Path(os.environ["SPX"])

    def generate(self, source, target, **options):
        self.path.write_text(source)
        return verify.generate(
            self.compiler, self.path, unique_result=target, **options
        )

    def test_recursive_precise_weak_blocked_and_unknown(self):
        target = "rank.down"
        report = self.generate(COUNTDOWN, target, rank_prefix=1)
        self.assertEqual(report["status"], "proved")
        self.assertEqual(
            report["uniqueness"], {"id": target, "status": "unique", "witness": None}
        )
        row = next(row for row in report["functions"] if row["id"] == target)
        self.assertEqual(row["rank"], [0])

        loose = COUNTDOWN.replace("result == payload", "result >= 0")
        loose = loose.replace("requires n >= 0", "requires n >= 0 && payload >= 0")
        loose = loose.replace("result == 7", "result >= 0")
        ambiguous = self.generate(loose, target, rank_prefix=1)
        self.assertEqual(ambiguous["status"], "refuted")
        self.assertTrue(
            all(row["status"] == "proved" for row in ambiguous["functions"])
        )
        decision = ambiguous["uniqueness"]
        self.assertEqual((decision["id"], decision["status"]), (target, "ambiguous"))
        self.assertTrue(
            all(isinstance(value, str) for value in decision["witness"]["args"])
        )
        answers = decision["witness"]["answers"]
        self.assertEqual(len(answers), 2)
        self.assertTrue(all(isinstance(value, str) for value in answers))
        self.assertNotEqual(*answers)

        broken = self.generate(
            loose.replace("{ payload }", "{ -1 }"), target, rank_prefix=1
        )
        self.assertEqual(broken["status"], "refuted")
        self.assertEqual(broken["uniqueness"]["status"], "blocked")
        row = next(r for r in broken["functions"] if r["id"] == target)
        self.assertEqual(row["replay"]["args"][0], "0")

        blocked = self.generate(loose.replace("n - 1", "n"), target, rank_prefix=1)
        self.assertEqual(blocked["status"], "incomplete")
        self.assertEqual(
            blocked["uniqueness"], {"id": target, "status": "blocked", "witness": None}
        )
        import scalar_unique

        with patch.object(scalar_unique, "solve", return_value=("unknown", None)):
            unknown = self.generate(COUNTDOWN, target, rank_prefix=1)
        self.assertEqual(unknown["status"], "incomplete")
        self.assertEqual(
            unknown["uniqueness"], {"id": target, "status": "unknown", "witness": None}
        )

    def test_candidate_safety_and_boolean_ambiguity(self):
        text = """module cases;
@id("cases.flag")
fn flag(x: bool) -> bool ensures x || result == false { x }
@id("cases.main")
fn main() -> i64 ensures result == 0 || 1 / (result - result) == 1 { 0 }
"""
        safe = self.generate(text, "cases.main")
        self.assertEqual(safe["uniqueness"]["status"], "unique")
        weak = self.generate(text, "cases.flag")
        self.assertEqual(weak["status"], "refuted")
        witness = weak["uniqueness"]["witness"]
        self.assertEqual(witness["args"], ["true"])
        self.assertEqual(sorted(witness["answers"]), ["false", "true"])
        import scalar_unique

        raw, _ = verify.review.compile_snapshot(self.compiler, text.encode())
        nodes, _ = verify.call_inventory.inventory(verify.review.decode(raw))
        for args, answers in [
            (["false"], ["false", "true"]),
            (["true"], ["true", "true"]),
        ]:
            with self.assertRaises(ValueError):
                scalar_unique.replay(nodes, "cases.flag", args, answers, bitwise=False)
        with self.assertRaises(ValueError):
            scalar_unique.replay(nodes, "cases.main", [], ["0", "1"], bitwise=False)

    def test_request_precise_and_runtime_fold_weak(self):
        source = (
            (HERE / "../../examples/request-web/requests.spx").resolve().read_text()
        )
        # Match the CLI's fresh solver context. Z3 resource consumption
        # can otherwise depend on which unrelated tests ran first.
        self.path.write_text(source)
        cmd = [
            sys.executable,
            "-IB",
            HERE / "verify_contracts.py",
            "--source",
            self.path,
            "--scratch",
            self.path.parent,
            "--compiler",
            self.compiler,
            "--unique-result",
            "requests.step",
        ]

        def run(*options, code=0):
            proc = subprocess.run([*cmd, *options], capture_output=True, timeout=90)
            self.assertEqual(proc.returncode, code, (proc.stderr, proc.stdout[-512:]))
            return proc.stdout

        raw = run()
        request = json.loads(raw)
        self.assertEqual(request["status"], "proved")
        prior = self.path.with_suffix(".json")
        prior.write_bytes(raw)
        verdict = json.loads(run("--verify", prior, "--verdict", "--max-bytes", "512"))
        self.assertEqual(
            verdict["items"][0]["uniqueness"],
            {"id": "requests.step", "status": "unique"},
        )
        self.path.write_text(source + "\n")
        self.assertEqual(run("--verify", prior, code=2), b"")
        self.assertEqual(
            request["uniqueness"],
            {"id": "requests.step", "status": "unique", "witness": None},
        )
        fold = self.generate((HERE / "runtime-fold.spx").read_text(), "folds.fold")
        self.assertEqual(fold["engine"], "affine_calls")
        self.assertEqual(fold["status"], "refuted")
        self.assertEqual(fold["uniqueness"]["status"], "ambiguous")
        witness = fold["uniqueness"]["witness"]
        self.assertEqual(len(witness["args"]), 2)
        self.assertNotEqual(*witness["answers"])


if __name__ == "__main__":
    unittest.main()
