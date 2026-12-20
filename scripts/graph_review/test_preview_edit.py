"""Exercise proof previews with real independently recompiled inputs."""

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
