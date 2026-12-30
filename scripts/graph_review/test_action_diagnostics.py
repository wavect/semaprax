"""CLI diagnostics from a refusing Web graph compiler are bounded and redacted."""

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent


class ActionDiagnostics(unittest.TestCase):
    def run_compiler(self, diagnostic):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            source = root / "input.spx"
            source.write_text("module example;\n")
            compiler = root / "compiler"
            (root / "diagnostic").write_bytes(diagnostic)
            compiler.write_text("#!/bin/sh\n/bin/cat ../diagnostic >&2\nexit 1\n")
            compiler.chmod(0o700)
            result = subprocess.run(
                [
                    sys.executable,
                    "-ISB",
                    str(HERE / "verify_actions.py"),
                    "--list-actions",
                    "--source",
                    str(source),
                    "--compiler",
                    str(compiler),
                    "--scratch",
                    str(root),
                ],
                capture_output=True,
                timeout=30,
            )
            self.assertEqual(result.returncode, 2, result.stderr)
            self.assertEqual(result.stdout, b"")
            self.assertLessEqual(len(result.stderr), 1024)
            self.assertEqual(len(result.stderr.splitlines()), 1)
            self.assertNotIn(b"snapshot.spx", result.stderr)
            return result.stderr

    def test_action_diagnostic_redacts_snapshot_and_keeps_location(self):
        stderr = self.run_compiler(
            b"error[SPX-P106]: expected closing bracket at snapshot.spx:8:12\n"
        )
        for part in (b"SPX-P106", b"expected closing bracket", b"8:12"):
            self.assertIn(part, stderr)

    def test_action_diagnostic_hostile_controls_and_multiline_dump(self):
        stderr = self.run_compiler(
            b"error[SPX-P106]: expected closing bracket\x1b[31m\x00 at snapshot.spx:8:12\n"
            b"PRIVATE_COMPILER_DUMP\n"
        )
        self.assertIn(b"SPX-P106", stderr)
        self.assertNotIn(b"\x1b", stderr)
        self.assertNotIn(b"\x00", stderr)
        self.assertNotIn(b"PRIVATE_COMPILER_DUMP", stderr)

    def test_action_diagnostic_unknown_and_oversized(self):
        stderr = self.run_compiler(b"panic: PRIVATE_COMPILER_DUMP\n")
        self.assertIn(b"Web graph refused input", stderr)
        self.assertNotIn(b"PRIVATE_COMPILER_DUMP", stderr)
        stderr = self.run_compiler(
            b"error[SPX-P106]: " + b"x" * 10000 + b" at snapshot.spx:8:12\n"
        )
        self.assertIn(b"8:12", stderr)
        self.assertIn(b"...", stderr)


if __name__ == "__main__":
    unittest.main()
