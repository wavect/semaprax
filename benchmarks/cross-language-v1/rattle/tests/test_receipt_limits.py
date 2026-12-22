"""Adversarial inputs at the shared receipt boundary."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from rattle import common


class ReceiptLimits(unittest.TestCase):
    def test_numeric_and_scalar_limits(self):
        for wire, code in (
            (b"1e1000", "non_finite_number"),
            (b"-1e+9999", "non_finite_number"),
            (b"9" * 5000, "integer_too_long"),
            (b"-" + b"9" * (common.MAX_DIGITS + 1), "integer_too_long"),
            (rb'{"x":["\udfff"]}', "invalid_unicode_scalar"),
            (rb'{"\ud810":0}', "invalid_unicode_scalar"),
            (rb'{"\ud810":0,"\ud810":1}', "duplicate_json_key"),
            (rb'{"outer":[{"token":"Bearer forbidden"}]}', "unredacted_secret_value"),
        ):
            with (
                self.subTest(code=code),
                self.assertRaises(common.EvidenceError) as caught,
            ):
                common.parse(wire)
            self.assertEqual(caught.exception.code, code)
        self.assertEqual(common.parse(rb'["\ud83d\ude00",1.25e1]'), ["😀", 12.5])
        self.assertEqual(
            common.parse(b"9" * common.MAX_DIGITS), 10**common.MAX_DIGITS - 1
        )

    def test_pins_consume_the_whole_string(self):
        for size, valid in ((40, common.is_hex40), (64, common.is_hex64)):
            self.assertTrue(valid("a" * size))
            self.assertFalse(valid("a" * size + "\n"))

    def test_depth(self):
        def nested(count):
            return b"[" * count + b"0" + b"]" * count

        common.parse(nested(common.MAX_DEPTH))
        for n in (common.MAX_DEPTH + 1, 2000):
            with self.assertRaisesRegex(common.EvidenceError, "json_too_deep"):
                common.parse(nested(n))

    def test_exact_limit_and_sentinel(self):
        with tempfile.TemporaryDirectory() as name:
            path = Path(name) / "sample"
            wire = b"{}" + b" " * (common.MAX_BYTES - 3) + b"\n"
            path.write_bytes(wire)
            self.assertEqual(common.load(path), ({}, common.sha256(wire)))
            with path.open("ab") as stream:
                stream.write(b" ")
            with self.assertRaisesRegex(common.EvidenceError, "input_too_large"):
                common.load(path)

    def test_cli_prints_only_a_structured_refusal(self):
        cli = Path(common.__file__).with_name("run.py")
        with tempfile.TemporaryDirectory() as name:
            path = Path(name) / "bad"
            for bad, code in (
                (rb'{"\ud810":9}', "invalid_unicode_scalar"),
                (b"1e900", "non_finite_number"),
            ):
                path.write_bytes(bad)
                result = subprocess.run(
                    [sys.executable, "-I", "-B", cli, "compare", path, path],
                    capture_output=True,
                    timeout=15,
                )
                self.assertEqual(result.returncode, 2)
                self.assertEqual(result.stdout, b"")
                self.assertEqual(json.loads(result.stderr)["error"], code)
