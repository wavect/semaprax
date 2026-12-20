"""Small protocol checks without invoking either compiler."""

from pathlib import Path
from subprocess import CompletedProcess, TimeoutExpired
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from native_pairs import entry, native


class NativeTests(unittest.TestCase):
    def test_entry_changes_only_main(self):
        prefix = b"module arithmetic {\n    fn add(n: Int) -> Int { return n }\n"
        source = (
            prefix
            + b"    fn main() -> Int {\n        print_int(add(3))\n        return 0\n    }\n}\n"
        )
        self.assertEqual(
            entry(source, "add(-5)"), source.replace(b"add(3)", b"add(0 - 5)")
        )
        for bad in (source + source, source.replace(b"print_int", b"other"), b""):
            with self.assertRaises(ValueError):
                entry(bad, "add(0)")
        with self.assertRaises(ValueError):
            entry(source, "add(3)\nprint_int(2)")

    def test_require_actual_execution_and_exact_output(self):
        args = SimpleNamespace(
            kodoc=Path("/kodoc"), runtime=Path("/runtime"), z3_library=None
        )
        for build, run, out, err, expected in [
            (1, 0, b"1\n", b"", "build_failed"),
            (0, 1, b"1\n", b"", "run_failed"),
            (0, 0, b"1\n", b"warning", "run_failed"),
            (0, 0, b"1", b"", "mismatch"),
            (0, 0, b"2\n", b"", "mismatch"),
            (0, 0, b"1\n", b"", "matched"),
        ]:

            def invoke(cmd, work, env, limit):
                if len(cmd) > 1:
                    (work / "result").write_bytes(b"fixture")
                    return CompletedProcess(cmd, build, b"", b""), 5
                return CompletedProcess(cmd, run, out, err), 7

            with self.subTest(expected=expected), patch("native_pairs.invoke", invoke):
                result = native(args, "kodo", b"fixture", b"1\n", 3)
                self.assertEqual(result["outcome"], expected)
                if expected == "matched":
                    self.assertEqual(result["warm_invocations_ns"], [7] * 3)
                else:
                    self.assertNotIn("warm_invocations_ns", result)
        with patch("native_pairs.invoke", side_effect=TimeoutExpired("test", 1)):
            self.assertEqual(
                native(args, "kodo", b"fixture", b"1\n")["outcome"], "build_timeout"
            )
