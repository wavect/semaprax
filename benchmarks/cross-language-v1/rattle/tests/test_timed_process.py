"""Finite stand-ins for a compiler that stops reading or leaves its pipes open."""

import hashlib
import os
import sys
import tempfile
import unittest

from rattle.common import EvidenceError
from rattle.latency import timed_run


@unittest.skipUnless(hasattr(os, "wait4"), "Unix process accounting")
class TimerIO(unittest.TestCase):
    def measure(self, script, stdin=None, timeout=5):
        with tempfile.TemporaryDirectory() as root:
            return timed_run(
                [sys.executable, "-I", "-c", script],
                cwd=root,
                env={},
                timeout_s=timeout,
                stdin=stdin,
                milestones={
                    "first_useful_diagnostic": "^diagnostic",
                    "complete_policy_decision": "^finished$",
                },
            )

    def test_deadline_includes_blocked_input_and_keeps_prior_bytes(self):
        sample = self.measure(
            "import time; print('diagnostic', flush=True); time.sleep(5)", b"x" * (2 << 20), timeout=0.5
        )
        self.assertTrue(sample["timed_out"])
        self.assertIsNone(sample["exit_code"])
        self.assertLess(sample["elapsed_us"], 3_000_000)
        self.assertFalse(sample["streams_complete"])
        self.assertEqual(sample["stdout_bytes"], 11)
        self.assertIsNotNone(sample["milestones_us"]["first_useful_diagnostic"])

    def test_inherited_pipe_cannot_outlive_deadline(self):
        sample = self.measure(
            "import subprocess,sys; subprocess.Popen([sys.executable,'-I','-c','import time; time.sleep(5)'])",
            timeout=0.5,
        )
        self.assertTrue(sample["timed_out"])
        self.assertFalse(sample["streams_complete"])
        self.assertLess(sample["elapsed_us"], 3_000_000)

    def test_eof_does_not_imply_exit(self):
        sample = self.measure("import os,time; os.close(1); os.close(2); time.sleep(5)", timeout=0.5)
        self.assertTrue(sample["streams_complete"])
        self.assertTrue(sample["timed_out"])

    def test_duplex_output_fragment_and_unterminated_last_line(self):
        data = b"x" * (512 << 10)
        sample = self.measure(
            "import sys; out=sys.stdout.buffer; err=sys.stderr.buffer;"
            "err.write(b'y'*262144+b'\\ndia'); err.flush();"
            "out.write(sys.stdin.buffer.read()+b'\\nfinished');"
            "err.write(b'gnostic\\n'); sys.exit(7)",
            data,
        )
        self.assertEqual(sample["exit_code"], 7)
        self.assertTrue(sample["streams_complete"])
        for stream, expected in (
            ("stdout", data + b"\nfinished"),
            ("stderr", b"y" * 262144 + b"\ndiagnostic\n"),
        ):
            self.assertEqual(sample[stream + "_bytes"], len(expected))
            self.assertEqual(sample[stream + "_sha256"], hashlib.sha256(expected).hexdigest())
        for stamp in sample["milestones_us"].values():
            self.assertLessEqual(stamp, sample["elapsed_us"])

    def test_overlong_line_stops_collection(self):
        with self.assertRaisesRegex(EvidenceError, "milestone_line_too_long"):
            self.measure("import sys; sys.stdout.buffer.write(b'x'*4194305)")

    def test_invalid_deadlines(self):
        for timeout in (True, 0, float("nan"), float("inf")):
            with self.assertRaisesRegex(EvidenceError, "timeout_required"):
                self.measure("", timeout=timeout)
