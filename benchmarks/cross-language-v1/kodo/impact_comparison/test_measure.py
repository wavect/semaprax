"""Offline controls for live test lifecycle parsing."""

import unittest
from types import SimpleNamespace
import measure


def result(out, err=b"", code=0):
    return SimpleNamespace(stdout=out, stderr=err, returncode=code)


class KodoLifecycle(unittest.TestCase):
    def test_empty_is_not_successful_test(self):
        obs = measure.kodo_observation(result(b"no tests found\n"), [])
        self.assertTrue(obs["empty"])
        self.assertEqual(obs["selected"], [])
        with self.assertRaises(ValueError):
            measure.kodo_observation(result(b"no tests found\n"), ["checks arithmetic"])

    def test_actual_failure_and_all_selection(self):
        output = (
            b"test checks arithmetic ... FAILED\n"
            b"test smoke check ... ok\n"
            b"\ntest result: FAILED. 1 passed; 1 failed; 0 skipped; 0 todo; 2 total\n"
        )
        error = b"assertion failed: assert_eq\n  left:  3\n  right: 2\n"
        obs = measure.kodo_observation(
            result(output, error), ["checks arithmetic", "smoke check"]
        )
        self.assertEqual((obs["passed"], obs["failed"]), (1, 1))
        for bad in [
            result(output, b""),
            result(output, error, 1),
            result(output + b"junk", error),
        ]:
            with self.assertRaises(ValueError):
                measure.kodo_observation(bad, ["checks arithmetic", "smoke check"])
        with self.assertRaises(ValueError):
            measure.kodo_observation(result(output, error), ["checks arithmetic"])

    def test_failure_does_not_become_success(self):
        output = (
            b"test checks arithmetic ... ok\n"
            b"\ntest result: ok. 1 passed; 0 failed; 0 skipped; 0 todo; 1 total\n"
        )
        with self.assertRaises(ValueError):
            measure.kodo_observation(result(output), ["checks arithmetic"])

    def test_invalid_compile_errors_and_missing_lifecycle(self):
        for fake in [
            result(b"", b"compiler error", 1),
            result(b"", b"compiler error"),
            result(b"test checks arithmetic ... FAILED\n"),
        ]:
            with self.assertRaises(ValueError):
                measure.kodo_observation(fake, ["checks arithmetic"])
