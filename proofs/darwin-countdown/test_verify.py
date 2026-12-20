"""Source and receipt boundaries. These tests do not invoke host tools."""

from contextlib import redirect_stderr, redirect_stdout
import io
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

import verify


class DriverTests(unittest.TestCase):
    def test_exact_input(self):
        data = verify.SOURCE.read_bytes()
        for n in (1, 254, 255, 65535):
            self.assertEqual(
                verify.argument(data.replace(b"down(3)", f"down({n})".encode())), n
            )
        for text in (b"0", b"03", b"65536", b"1+1", b"-1"):
            with self.assertRaises(ValueError):
                verify.argument(data.replace(b"down(3)", b"down(" + text + b")"))
        for change in (
            data.replace(b"x - 1", b"x - 2"),
            data.replace(b"result == 0", b"true"),
            data + b"\n",
        ):
            with self.assertRaises(ValueError):
                verify.argument(change)

    def test_lean_inventory_refuses_drift(self):
        version = (0, b"Lean (version 4.34.0, arm64)\n", b"")
        for bad in ((0, b"", b""), (0, b"sorryAx\n", b""), (1, b"", b"error")):
            with (
                patch.object(verify.check, "run_command", side_effect=[version, bad]),
                self.assertRaises(ValueError),
            ):
                verify.theorem(Path("/lean"), Path("/scratch"))

    def test_bad_receipt_emits_nothing(self):
        with tempfile.TemporaryDirectory() as work:
            prior = Path(work) / "old"
            prior.write_bytes(b'{"changed":true}\n')
            args = [
                "verify",
                "--study",
                "--compiler",
                "/compiler",
                "--lean",
                "/lean",
                "--clang",
                "/clang",
                "--scratch",
                work,
                "--verify",
                str(prior),
            ]
            output = io.TextIOWrapper(io.BytesIO())
            err = io.StringIO()
            with (
                patch.object(sys, "argv", args),
                patch.object(verify, "generate", return_value={"changed": False}),
                redirect_stderr(err),
                redirect_stdout(output),
            ):
                self.assertEqual(verify.main(), 2)
            self.assertIn("receipt drift", err.getvalue())
            self.assertEqual(output.buffer.getvalue(), b"")
