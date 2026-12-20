"""Controls for the replay boundary. These tests never launch a compiler."""

import json
from pathlib import Path
import unittest
from unittest.mock import patch

import verify_matched as replay


class Replay(unittest.TestCase):
    def setUp(self):
        self.tool = Path(__file__).resolve()
        self.report = json.loads(self.tool.with_name("matched-local.json").read_bytes())
        self.report["tools"].update(
            dict.fromkeys(
                ["original", "revised", "ailang"], replay.m.file_sha(self.tool)
            )
        )

    def check(self, raw):
        replay.verify(raw, self.tool, self.tool, self.tool, self.tool.parent)

    def test_exact_except_timings(self):
        raw = json.dumps(self.report).encode()
        with patch.object(replay.trial, "observe", return_value=self.report):
            tool = self.report["cases"][0]["tools"]["revised"]
            tool["elapsed_ns"][1] += 1
            self.check(raw)
            for key, value in [
                ("rounds", True),
                ("unexpected", {}),
                ("outcome", "unsupported"),
            ]:
                with patch.dict(tool, {key: value}), self.assertRaises(ValueError):
                    self.check(raw)
            tool["suggest"]["o200k_base"] += 1
            with self.assertRaises(ValueError):
                self.check(raw)

    def test_drift_and_malformed_inputs_refuse_before_launch(self):
        with patch.object(replay.trial, "observe") as invoke:
            for raw in [b'{"cases":[],"cases":[]}', b"x" * (4 * 1024 * 1024 + 1)]:
                with self.assertRaises(ValueError):
                    self.check(raw)
            tool = self.report["cases"][0]["tools"]["ailang"]
            for elapsed in [
                [],
                [1, 2],
                [1, True, 3],
                [0, 2, 3],
                [-1, 2, 3],
                [1, 2, 2**63],
            ]:
                with (
                    patch.dict(tool, {"elapsed_ns": elapsed}),
                    self.assertRaises(ValueError),
                ):
                    self.check(json.dumps(self.report).encode())
            self.report["tools"]["original"] = "/untrusted/command"
            with self.assertRaisesRegex(ValueError, "tool identity"):
                self.check(json.dumps(self.report).encode())
            invoke.assert_not_called()
