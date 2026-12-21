"""Focused transport tests. Set SPX and SEMAPRAX_AUDIT_SCRATCH for the CLI."""

import json
import os
from pathlib import Path
import subprocess
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import prepare as p  # noqa: E402


def answers():
    return {task: data[-2] for task, data in p.c.suite.TASKS.items()}


def wire(values):
    return json.dumps(values).encode()


class Transport(unittest.TestCase):
    def test_strict_envelope(self):
        raw = wire(answers())
        self.assertEqual(p.decode(raw, True), answers())
        for bad in (
            b"",
            b"[]",
            b"{}",
            raw + b"{}",
            raw + b"\xff",
            b"[" * 3000 + b"]" * 3000,
            raw[:-1] + b',"residue":"0"}',
            wire(answers() | {"x": "x"}),
            raw + b" " * p.MAX_INPUT,
        ):
            with self.assertRaises(ValueError):
                p.decode(bad, True)
        for value in (None, False, 4, [], {}, " ", "\ud800", "x" * 4097):
            with self.assertRaises(ValueError):
                p.decode(wire(answers() | {"interval": value}), True)

    def test_drift_never_returns_a_bundle(self):
        files = {k: p.c.assemble(k, v) for k, v in answers().items()}
        with (
            patch.object(p, "fingerprint", side_effect=["a", "b"]),
            patch.object(p.c.base, "phase", return_value="passed"),
            self.assertRaisesRegex(ValueError, "compiler drift"),
        ):
            p.prepare(Path(__file__).resolve(), p.HERE, wire(files), "raw")


@unittest.skipUnless(
    os.getenv("SPX") and os.getenv("SEMAPRAX_AUDIT_SCRATCH"),
    "compiler and scratch required",
)
class Live(unittest.TestCase):
    def invoke(self, values, *args, failure=False):
        result = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                p.__file__,
                "--compiler",
                os.environ["SPX"],
                "--scratch",
                os.environ["SEMAPRAX_AUDIT_SCRATCH"],
                *args,
            ],
            input=wire(values),
            capture_output=True,
            timeout=100,
        )
        self.assertEqual(result.returncode, 2 if failure else 0, result.stderr)
        if failure:
            self.assertFalse(result.stdout)
            self.assertIn(b"bundle refused", result.stderr)
            return result.stderr
        self.assertFalse(result.stderr)
        return json.loads(result.stdout)

    def test_exact_or_explicit_preview(self):
        batch = self.invoke(answers(), "--mode", "expressions")
        files = {k: v["source"] for k, v in batch["files"].items()}
        exact = self.invoke(files)
        self.assertEqual(exact["mode"], "raw")
        self.assertEqual(exact["files"], batch["files"])
        for name, text in files.items():
            self.assertTrue(text.endswith("\n"))
            self.assertEqual(exact["files"][name]["sha256"], p.c.digest(text.encode()))
        files["compose"] = files["compose"].rstrip("\n")
        self.assertIn(b"SPX-G170", self.invoke(files, failure=True))
        preview = self.invoke(files, "--mode", "format-preview")
        self.assertEqual(preview["mode"], "format-preview")
        self.assertEqual(preview["files"], exact["files"])

    def test_no_partial_output(self):
        for bad in ("0", "0 }\nfn extra() -> i64 { 0", "0 // comment", "read_file()"):
            error = self.invoke(
                answers() | {"compose": bad}, "--mode", "expressions", failure=True
            )
            self.assertIn(b"compose", error)


if __name__ == "__main__":
    unittest.main()
