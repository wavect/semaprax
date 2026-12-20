"""Offline controls for the fixed paired mutation cases and runtime lifecycle."""

from types import SimpleNamespace
import unittest
import json
from pathlib import Path
import tempfile
import sys
from unittest.mock import patch
import paired


def result(stdout, stderr=b"", code=0):
    return SimpleNamespace(stdout=stdout, stderr=stderr, returncode=code)


class PairedTests(unittest.TestCase):
    def test_drift_between_suites(self):
        base = dict(status="completed", compiler="same", tools={"analysis": "a"})
        for key in ("tools", "compiler"):
            changed = dict(base)
            changed[key] = "different"
            wires = [(json.dumps(v).encode(), 0) for v in (base, changed)]
            with (
                tempfile.TemporaryDirectory() as work,
                patch.object(paired.measure.mutation, "run", side_effect=wires),
            ):
                with self.assertRaisesRegex(ValueError, "suite tool identity drift"):
                    paired.measure.measure(Path("/unused"), Path(work))

    def test_excess_output_is_refused(self):
        with tempfile.TemporaryDirectory() as work:
            for stream in ("stdout", "stderr"):
                with self.assertRaisesRegex(ValueError, "output limit"):
                    paired.invoke(
                        [
                            sys.executable,
                            "-I",
                            "-B",
                            "-c",
                            f"import sys; sys.{stream}.write('x'*1048577)",
                        ],
                        Path(work),
                        {},
                    )

    def test_six_sources_and_assertion_inventory(self):
        for suite in ("weak", "strong"):
            for variant in ("baseline", "detected", "survivor"):
                kodo, spx = paired.sources(suite, variant)
                self.assertEqual(
                    spx, (paired.HERE / f"{suite}-{variant}.spx").read_bytes()
                )
                self.assertIn(b'test "test.zero"', kodo)
                self.assertEqual(b'test "test.other"' in kodo, suite == "strong")
                self.assertEqual(
                    [x[0] for x in paired.expected(suite, variant)],
                    ["test.zero", "test.other"] if suite == "strong" else ["test.zero"],
                )
        with self.assertRaises(ValueError):
            paired.sources("bad", "baseline")

    def test_lifecycle_and_detailed_failures(self):
        out = (
            b"test test.zero ... ok\ntest test.other ... FAILED\n\n"
            b"test result: FAILED. 1 passed; 1 failed; 0 skipped; 0 todo; 2 total\n"
        )
        err = b"assertion failed: assert_eq\n  left:  21\n  right: 20\n"
        want = paired.expected("strong", "survivor")
        obs = paired.observe(result(out, err), want)
        self.assertEqual(
            (obs["passed"], obs["failed"], obs["skipped"], obs["todo"]), (1, 1, 0, 0)
        )
        for bad in (
            result(out, err, 1),
            result(out, b""),
            result(out, err + b"extra"),
            result(out.replace(b"1 failed", b"0 failed"), err),
            result(out.replace(b"0 skipped", b"1 skipped"), err),
            result(out.replace(b"test.other", b"wrong"), err),
        ):
            with self.assertRaises(ValueError):
                paired.observe(bad, want)

    def test_success_and_empty_runner_are_not_equivalent(self):
        out = b"test test.zero ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 skipped; 0 todo; 1 total\n"
        want = paired.expected("weak", "baseline")
        self.assertEqual(paired.observe(result(out), want)["passed"], 1)
        for bad in (
            result(b"no tests found\n"),
            result(out, b"error"),
            result(out, b"", 1),
        ):
            with self.assertRaises(ValueError):
                paired.observe(bad, want)
