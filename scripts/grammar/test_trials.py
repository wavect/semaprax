"""Small, deterministic paired-decoding captures. No model or generated code runs."""

import contextlib
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import decode
import trials


SOURCE = b'\r\nfn main() uses { process.stdout.write } { println("[end of text]"); }'


class Capture(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.model = self.root / "model"
        self.model.write_bytes(b"fixture")
        self.keep = self.root / "paired"
        self.log = self.keep / trials.LOG

    def score(self, *outputs, replay=False, legacy=False, tokens=120, count=1):
        output = io.StringIO()
        with contextlib.redirect_stdout(output), patch.object(
            decode, "refusal", return_value=None
        ) as scorer, patch.object(subprocess, "run", side_effect=outputs) as run:
            decode.main("spx", "llama", "-" if replay else self.model, self.keep,
                        count=count, tokens=tokens, legacy_replay=legacy)
            self.assertEqual(run.call_count, len(outputs))
        return output.getvalue(), scorer.call_count

    def capture(self):
        self.score(*[subprocess.CompletedProcess([], 0, SOURCE + b"\nfn extra() {}")]*2)

    def test_exact_capture_and_replay(self):
        self.capture()
        self.assertEqual((self.keep / "free-0.spx").read_bytes(), SOURCE)
        header, free, held = map(json.loads, self.log.read_bytes().splitlines())
        self.assertEqual(header["tasks"][0]["prompt"], decode.prompt(decode.TASKS[0]))
        self.assertEqual(header["model_sha256"], trials.digest(b"fixture"))
        self.assertEqual(free["output_sha256"], held["output_sha256"])
        self.assertEqual(free["output_sha256"], trials.digest(SOURCE))
        self.model.unlink()
        out, calls = self.score(replay=True)
        self.assertEqual(out.count("1 pass check"), 2)
        self.assertEqual(calls, 4)

    def test_timeout_and_empty_completion_are_distinct(self):
        self.score(subprocess.TimeoutExpired("model", 150), subprocess.CompletedProcess([], 0, b""))
        out, calls = self.score(replay=True)
        self.assertEqual(calls, 0)
        self.assertIn("timeouts 1", out.splitlines()[0])
        self.assertIn("timeouts 0", out.splitlines()[1])

    def test_no_overwrite_even_on_last_candidate(self):
        self.keep.mkdir()
        path = self.keep / "grammar-2.spx"
        path.write_bytes(b"keep")
        with self.assertRaisesRegex(SystemExit, "fresh"):
            self.score(count=3)
        self.assertEqual(list(self.keep.iterdir()), [path])
        self.assertEqual(path.read_bytes(), b"keep")

    def test_reject_drift_and_partial_pair_before_scoring(self):
        self.capture()
        for name in (trials.LOG, "grammar-0.spx", "decode.gbnf"):
            path = self.keep / name
            original = path.read_bytes()
            with self.subTest(path=name), patch.object(decode, "refusal") as no_score:
                path.write_bytes(original[:len(original)//2])
                with self.assertRaisesRegex(SystemExit, "cannot replay"):
                    decode.main("spx", "llama", "-", self.keep, 1)
                no_score.assert_not_called()
            path.write_bytes(original)
        with self.assertRaisesRegex(SystemExit, "request"):
            self.score(replay=True, tokens=121)
        with self.assertRaisesRegex(SystemExit, "bypass"):
            self.score(replay=True, legacy=True)

    def test_legacy_replay_has_no_timeout_evidence(self):
        self.keep.mkdir()
        for kind in trials.KINDS:
            (self.keep / trials.filename(kind, 0)).write_bytes(b"\n")
        with self.assertRaisesRegex(SystemExit, "missing attempt log"):
            self.score(replay=True)
        out, calls = self.score(replay=True, legacy=True)
        self.assertEqual(calls, 0)
        self.assertEqual(out.count("timeouts unknown"), 3)
        self.assertFalse(self.log.exists())
