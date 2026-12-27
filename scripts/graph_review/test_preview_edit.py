"""Exercise proof previews with real independently recompiled inputs."""

import copy
import importlib.util
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import unittest

import preview_edit as preview

HERE = Path(__file__).resolve().parent
VERA = HERE.parents[1] / "benchmarks/cross-language-v1/vera"


class Decisions(unittest.TestCase):
    def test_incomplete_is_never_clear(self):
        same = dict(lost=0, removed=0)
        self.assertEqual(preview.decision("incomplete", same, "compatible"), "review")
        self.assertEqual(preview.decision("proved", same, "unchecked"), "review")
        self.assertEqual(
            preview.decision("proved", dict(lost=0, removed=1), "compatible"), "review"
        )
        self.assertEqual(preview.decision("proved", same, "breaking"), "refuted")

    def test_archived_countdown_replays_stay_on_the_failing_functions(self):
        receipts = json.loads((VERA / "induction-replay.json").read_bytes())
        reports = receipts["observations"]["semaprax"]

        def snapshot(name, base):
            # The archive retains the full reports and graph hashes, not the
            # graph bytes. Supply only the matching inventory for these two
            # source fixtures. LivePreview exercises actual recompilation.
            report = reports[name]
            source = (VERA / "recursion" / (name + ".spx")).read_bytes()
            self.assertEqual(report["input"]["source"], preview.review.digest(source))
            x = dict(kind="place", place=dict(root="x"))
            zero = dict(kind="int", value="0")
            post = dict(
                kind="binary", op="==",
                left=dict(kind="place", place=dict(root="result")), right=zero,
            )
            common = dict(
                kind="function", persistent=True, result_id="result", ensures_graph=[post]
            )
            main = dict(
                common, id="app.main", params=[], requires_graph=[],
                body=dict(
                    kind="call", id="declaration:8:app.main:expression:9:body.tail",
                    callee="lib.down", args=[dict(kind="int", value="3")],
                ),
            )
            step = dict(
                kind="call", id="declaration:8:lib.down:expression:19:body.tail.else.tail",
                callee="lib.down",
                args=[dict(kind="binary", op="-", left=x, right=dict(kind="int", value="1"))],
            )
            down = dict(
                common, id="lib.down", params=[dict(id="x")],
                requires_graph=[dict(kind="binary", op=">=", left=x, right=zero)],
                body={
                    "kind": "if",
                    "condition": dict(kind="binary", op="==", left=x, right=zero),
                    "then": dict(kind="int", value=base),
                    "else": step,
                },
            )
            return report, {"nodes": [main, down]}, None

        good = snapshot("good", "0")
        bad = snapshot("bad_base", "1")
        original = copy.deepcopy(bad[0])
        failure = original["functions"][0]["replay"]["failure"]
        self.assertEqual((failure["function"], failure["phase"]), ("lib.down", "ensures"))
        for left, right, kind, status, side in [
            (good, bad, "lost", "refuted", "after"),
            (bad, good, "recovered", "review", "before"),
        ]:
            full = preview.compare("induction", {}, left, right)
            self.assertEqual(full[side], original)
            self.assertEqual(full["status"], status)
            counts = full["delta"]["counts"]
            self.assertEqual(
                (counts[kind], counts["unchanged"], counts["changed"]), (6, 3, 0)
            )
            changes = full["delta"]["changes"]
            self.assertEqual(len(changes), 6)
            for change in changes:
                self.assertEqual(change["kind"], kind)
                self.assertNotIn(change["phase"], ("requires", "domain"))
                self.assertNotIn("replay", change[side])
            digest = preview.review.digest(preview.review.encode(full))
            compact = preview.brief(full, digest)
            self.assertEqual(len(compact["changes"]), 6)
            self.assertEqual(compact["status"], status)


@unittest.skipUnless(
    os.environ.get("SPX") and importlib.util.find_spec("z3"),
    "set SPX and install z3-solver",
)
class LivePreview(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.cases = runpy.run_path(str(VERA / "measure.py"))["fixtures"]("semaprax")

    def run_preview(self, profile, a, b, code, *extra):
        before, after = self.root / "old.spx", self.root / "new.spx"
        before.write_bytes(a)
        after.write_bytes(b)
        proc = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                HERE / "preview_edit.py",
                "--profile",
                profile,
                "--compiler",
                os.environ["SPX"],
                "--scratch",
                self.root,
                "--before",
                before,
                "--after",
                after,
                *extra,
            ],
            capture_output=True,
            timeout=120,
        )
        self.assertEqual(proc.returncode, code, proc.stderr)
        self.assertEqual((before.read_bytes(), after.read_bytes()), (a, b))
        if code == 2:
            self.assertFalse(proc.stdout)
            self.assertIn(b"refused", proc.stderr)
            return
        self.assertFalse(proc.stderr)
        return json.loads(proc.stdout)

    def test_weakening_and_loss(self):
        old = self.cases["identity"]
        for key in ["relaxed_post", "narrowed_pre", "wrong_body"]:
            with self.subTest(key=key):
                row = self.run_preview("body", old, self.cases[key], 3, "--compact")
                self.assertEqual(row["counts"]["lost"], int(key == "wrong_body"))
                self.assertEqual(
                    row["contracts"],
                    "compatible" if key == "wrong_body" else "breaking",
                )

    def test_repair_and_replay(self):
        a, b = self.cases["wrong_body"], self.cases["identity"]
        report = self.run_preview("body", a, b, 0)
        self.assertEqual(report["delta"]["counts"]["recovered"], 1)
        prior = self.root / "proof"
        prior.write_bytes(preview.review.encode(report))
        short = self.run_preview("body", a, b, 0, "--compact", "--verify", prior)
        self.assertEqual(short["full"], preview.review.digest(prior.read_bytes()))
        self.run_preview("body", b, b, 2, "--verify", prior)
        self.run_preview("body", a, b, 2, "--max-bytes", "1")
        self.run_preview("body", a, b"invalid", 2)

    def test_profiles(self):
        for profile, folder, good, bad in [
            ("calls", "calls", "generic_good", "generic_bad"),
            ("templates", "calls", "generic_good", "generic_bad"),
            ("induction", "recursion", "good", "bad_base"),
        ]:
            with self.subTest(profile=profile):
                left, right = [
                    (VERA / folder / (name + ".spx")).read_bytes()
                    for name in (good, bad)
                ]
                row = self.run_preview(profile, left, right, 3, "--compact")
                self.assertGreater(row["counts"]["lost"], 0)
                self.assertEqual(row["contracts"], "unchecked")
                if profile == "induction":
                    self.assertEqual(row["counts"]["lost"], 6)
                    self.assertEqual(row["counts"]["unchanged"], 3)
                    self.assertNotIn("changed", row["counts"])
