"""Opt-in single and paired refinement checks for contracted affine folds."""

import hashlib
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
FIXTURE = HERE / "contracted-fold.spx"


@unittest.skipUnless(
    os.environ.get("SPX") and importlib.util.find_spec("z3"), "SPX and Z3 required"
)
class LiveFoldRefinement(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name).resolve()

    def check_sources(self, texts, code, *extra, target="folds.main"):
        inputs = []
        options = ["--source"] if len(texts) == 1 else ["--before", "--after"]
        for option, text in zip(options, texts, strict=True):
            path = self.root / (option[2:] + ".spx")
            path.write_text(text)
            inputs.extend((option, path))
        proc = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                HERE / "refinement.py",
                "--compiler",
                os.environ["SPX"],
                "--scratch",
                self.root,
                *inputs,
                "--root",
                target,
                "--affine",
                *extra,
            ],
            capture_output=True,
            timeout=120,
        )
        self.assertEqual(proc.returncode, code, (proc.stderr, proc.stdout[-900:]))
        self.assertEqual(proc.stderr, b"")
        for path, text in zip(inputs[1::2], texts, strict=True):
            self.assertEqual(path.read_text(), text)
        return proc.stdout

    def test_affine_changed_return_uniqueness_and_receipt(self):
        exact = (
            FIXTURE.read_text()
            .replace("count = 12000000", "count = 2")
            .replace("result == 2552465940", "result == 19344")
        )
        weak = exact.replace("result == 19344", "result >= 0 && result < 4294967296")
        changed = weak.replace("acc * 31", "acc * 32")

        def run(left, right, code, *extra):
            return self.check_sources([left, right], code, *extra)

        raw = run(weak, changed, 3, "--same-return")
        report = json.loads(raw)
        self.assertEqual(report["violations"], ["changed_return"])
        before_fold = report["snapshots"]["before"]["affine_folds"]["folds.fold"]
        after_fold = report["snapshots"]["after"]["affine_folds"]["folds.fold"]
        self.assertNotEqual(before_fold, after_fold)
        row = next(q for q in report["queries"] if q["name"] == "changed_return")
        self.assertEqual(row["status"], "sat")
        self.assertEqual(row["checks"]["before"]["actual"], "19344")
        self.assertEqual(row["checks"]["after"]["actual"], "20608")
        observation = report["observations"][row["observation"]]
        for side, expected in (("before", "19344"), ("after", "20608")):
            self.assertEqual(observation[side]["kind"], "returned")
            self.assertEqual(
                observation[side]["evidence"]["outcome"]["value"], expected
            )
        receipt = self.root / "full.json"
        receipt.write_bytes(raw)
        self.assertEqual(
            run(weak, changed, 3, "--same-return", "--verify", receipt), raw
        )
        verdict = json.loads(
            run(weak, changed, 3, "--same-return", "--verify", receipt, "--verdict")
        )
        self.assertEqual(verdict["schema"], "semaprax.contract-refinement-verdict.v1")
        self.assertEqual(verdict["violations"], ["changed_return"])

        loosened = json.loads(run(exact, weak, 3, "--require-unique"))
        self.assertEqual(loosened["violations"], ["added_result", "after_ambiguous"])
        rows = {q["name"]: q for q in loosened["queries"]}
        self.assertEqual(rows["changed_return"]["status"], "unsat")
        self.assertEqual(rows["after_ambiguous"]["status"], "sat")

    def test_affine_unique_verdict_and_short_demonstration(self):
        source = FIXTURE.read_text()

        def run(text, code, *extra):
            return self.check_sources([text], code, *extra)

        raw = run(source, 0)
        report = json.loads(raw)
        self.assertEqual(report["status"], "unique")
        self.assertEqual(report["profile"], "pure-bool-i64-affine.v1")
        fold = report["snapshot"]["affine_folds"]["folds.fold"]
        self.assertEqual((fold["scale"], fold["offset"]), ("2087100417", "4161258112"))
        self.assertTrue(
            {"fold_shape.py", "fold_math.py", "fold_contracts.py", "fold_replay.py"}
            <= report["tools"]["proof"]["review"].keys()
        )
        receipt = self.root / "receipt.json"
        receipt.write_bytes(raw)
        verdict = json.loads(
            run(
                source,
                0,
                "--verify",
                str(receipt),
                "--verdict",
                "--max-bytes",
                "512",
            )
        )
        self.assertEqual(verdict["schema"], "semaprax.result-ambiguity-verdict.v1")
        self.assertEqual(verdict["full"], "sha256:" + hashlib.sha256(raw).hexdigest())
        self.assertEqual(verdict["status"], "unique")

        weak = source.replace("count = 12000000", "count = 2").replace(
            "result == 2552465940", "result >= 0 && result <= 4294967295"
        )
        result = json.loads(run(weak, 3, "--answer", "5", "--demonstrate"))
        self.assertEqual(result["status"], "ambiguous")
        self.assertEqual(result["second"]["proof"]["status"], "proved")
        self.assertEqual(
            result["second"]["observation"]["evidence"]["outcome"]["value"], "5"
        )
        for changed in (
            source.replace("seed < 4294967296", "seed <= 4294967296"),
            source.replace("count -= 1", "count -= 2"),
        ):
            with self.subTest(changed=changed):
                self.assertNotEqual(changed, source)
                self.assertEqual(json.loads(run(changed, 4))["status"], "incomplete")

    def test_exact_contract_for_every_word_seed(self):
        source = (HERE / "exact-fold.spx").read_text()
        report = json.loads(self.check_sources([source], 0, target="folds.exact"))
        self.assertEqual(report["status"], "unique")
        self.assertEqual(report["query"]["status"], "unsat")
        self.assertEqual(report["signature"]["parameters"], ["i64"])
        self.assertEqual(
            report["snapshot"]["dependencies"]["paths"]["folds.fold"],
            ["folds.exact", "folds.fold"],
        )

    def test_affine_leaf_replay_and_limits(self):
        source = FIXTURE.read_text()
        short = source.replace("count = 12000000", "count = 2")
        example = ("--arg", "1", "--answer", "5")
        leaf = json.loads(self.check_sources([short], 3, *example, target="folds.fold"))
        self.assertEqual(leaf["query"]["checks"]["actual"], "992")
        self.assertEqual(leaf["query"]["checks"]["check"]["status"], "accepted")
        rejected = json.loads(
            self.check_sources(
                [short.replace("result < 4294967296", "result < 0")],
                3,
                target="folds.fold",
            )
        )
        self.assertEqual(rejected["status"], "refuted")
        self.assertEqual(
            rejected["proof"]["obligations"][-1]["replay"]["mode"], "interpreter_trace"
        )
        long = json.loads(
            self.check_sources([source], 4, *example, target="folds.fold")
        )
        self.assertEqual(long["status"], "incomplete")
        self.assertEqual(long["query"]["reason"], "fold replay limit")
        self.assertIsNone(long["query"]["arguments"])
        self.assertNotIn("observation", long["query"])
        failed = json.loads(self.check_sources([source.replace("2552465940", "0")], 4))
        self.assertEqual(
            failed["proof"]["obligations"][-1]["reason"], "fold replay limit"
        )
        pair = json.loads(self.check_sources([source, source], 4))
        self.assertEqual(pair["status"], "incomplete")
        self.assertEqual(pair["observations"], [])
        row = next(q for q in pair["queries"] if q["name"] == "shared_input")
        self.assertEqual(
            (row["status"], row["reason"]), ("unknown", "fold replay limit")
        )


if __name__ == "__main__":
    unittest.main()
