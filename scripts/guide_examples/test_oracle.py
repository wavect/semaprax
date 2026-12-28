"""Guide selection, exact wire controls and live coverage replay."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import oracle

GUIDE = (oracle.HERE.parents[1] / "docs/AGENT-QUICK-REFERENCE.md").read_bytes()
SPX = os.environ.get("SPX")


class Controls(unittest.TestCase):
    def test_bad_selection(self):
        for names in [[], ["does_not_exist"], ["hello", "hello"]]:
            with self.subTest(names=names), self.assertRaises(ValueError):
                oracle.select(GUIDE, names)

    def test_guide_and_source_pins(self):
        edited = GUIDE.replace(b"origin with { y: 10 }", b"origin with { y: 11 }", 1)
        self.assertNotEqual(edited, GUIDE)
        with (
            patch.object(oracle, "GUIDE", oracle.search.digest(edited)),
            self.assertRaisesRegex(ValueError, "example drift"),
        ):
            oracle.select(edited, ["data"])
        with self.assertRaisesRegex(ValueError, "guide drift"):
            oracle.select(GUIDE + b"\n", ["hello"])
        for changed in [
            GUIDE.replace(b"    42\n", b"    43\n", 1),
            b"# Sample\n",
            GUIDE[:180],
        ]:
            with (
                patch.object(oracle, "GUIDE", oracle.search.digest(changed)),
                self.assertRaises(ValueError),
            ):
                oracle.select(changed, ["hello"])

    def test_reviewed_examples_and_recursive_measure(self):
        names = list(oracle.CASES)
        selected = oracle.select(GUIDE, names)
        self.assertEqual(list(selected), names)
        source = selected["recursion"]
        previous = source.replace(b"    decreases n\n", b"", 1)
        self.assertEqual(
            oracle.search.digest(previous),
            "sha256:ae069fb5138e8ee40bca786a9347e55ad07cb06b03c0ab6e3cee42b938328764",
        )
        self.assertEqual(oracle.CASES["recursion"][2], 55)
        edited = GUIDE.replace(source, previous, 1)
        self.assertNotEqual(edited, GUIDE)
        with (
            patch.object(oracle, "GUIDE", oracle.search.digest(edited)),
            self.assertRaisesRegex(ValueError, "example drift"),
        ):
            oracle.select(edited, ["recursion"])

    def test_partial_execution(self):
        with (
            tempfile.TemporaryDirectory() as d,
            patch.object(oracle, "read_guide", return_value=GUIDE),
            patch.object(oracle, "select", return_value={"hello": b"safe"}),
            patch.object(oracle, "evaluate", return_value={"case": "hello"}),
            self.assertRaisesRegex(ValueError, "partial coverage"),
        ):
            oracle.generate(Path(sys.executable), Path(d), ["hello", "convert"])

    def test_invalid_fuel(self):
        for steps in (True, 0, -1, 1_000_001, 2.0):
            with self.assertRaisesRegex(ValueError, "invalid fuel"):
                oracle.expected_wire(b"", "sha256:" + "0" * 64, 42, steps)

    def test_malformed_or_wrong_interpreter_response(self):
        source = oracle.select(GUIDE, ["hello"])["hello"]
        rev = "sha256:" + "a" * 64
        good = oracle.expected_wire(source, rev, 42, 2)
        accepted = oracle.search.encode(
            dict(status="verified", revision=rev, path="probe.spx")
        )
        with tempfile.TemporaryDirectory() as d:
            for reply in [
                (0, oracle.expected_wire(source, rev, 43, 2), b""),
                (0, oracle.expected_wire(source + b" ", rev, 42, 2), b""),
                (0, oracle.expected_wire(source, "sha256:" + "b" * 64, 42, 2), b""),
                (0, good.replace(b'"bytes":', b'"bytes":1,"bytes":'), b""),
                (0, good.replace(b'"returned"', b'"failed"'), b""),
                (0, good + b"\n", b""),
                (1, good, b""),
                (0, good, b"error"),
                (0, b"", b""),
            ]:
                with (
                    self.subTest(reply=reply),
                    patch.object(
                        oracle.audit,
                        "run_command",
                        side_effect=[(0, accepted, b""), reply],
                    ),
                    self.assertRaises(ValueError),
                ):
                    oracle.evaluate("spx", Path(d), "hello", source)


@unittest.skipUnless(SPX, "set SPX to a trusted absolute compiler")
class Live(unittest.TestCase):
    def invoke(self, scratch, *args):
        return subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                oracle.__file__,
                "--compiler",
                SPX,
                "--scratch",
                scratch,
                *args,
            ],
            capture_output=True,
            timeout=120,
        )

    def test_scalar_positions_in_installed_guide(self):
        with tempfile.TemporaryDirectory() as d:
            guide = oracle.read_guide(Path(SPX), Path(d))
            self.assertEqual(guide, GUIDE)
            self.assertEqual(oracle.search.digest(guide), oracle.GUIDE)
            for name in (b"string_scalar_at", b"string_byte_offset", b"string_find_scalar"):
                self.assertIn(b"`" + name + b"(s,", guide)

    def test_complete_replay(self):
        with tempfile.TemporaryDirectory() as d:
            first = self.invoke(d, "--all")
            self.assertEqual(first.returncode, 0, first.stderr)
            doc = json.loads(first.stdout)
            self.assertEqual(doc["requested"], list(oracle.CASES))
            self.assertEqual([r["case"] for r in doc["results"]], doc["requested"])
            self.assertEqual(
                [r["i64"] for r in doc["results"]],
                [42, 25, 55, 30, 2, 3, 0, 2, 42],
            )
            self.assertEqual(list(Path(d).iterdir()), [])
            receipt = Path(d) / "receipt"
            receipt.write_bytes(first.stdout)
            second = self.invoke(d, "--all", "--verify", receipt)
            self.assertEqual((second.returncode, second.stdout), (0, first.stdout))

    def test_missing_duplicate_partial_and_stale(self):
        with tempfile.TemporaryDirectory() as d:
            receipt = Path(d) / "receipt"
            selected = ["--case", "hello", "--case", "vec"]
            first = self.invoke(d, *selected)
            self.assertEqual(first.returncode, 0, first.stderr)
            receipt.write_bytes(first.stdout)
            for args in [
                [],
                ["--case", "hello", "--case", "hello"],
                ["--case", "vec", "--case", "hello", "--verify", receipt],
            ]:
                bad = self.invoke(d, *args)
                self.assertEqual((bad.returncode, bad.stdout), (1 if args else 2, b""))
            doc = json.loads(first.stdout)
            doc["results"].pop()
            receipt.write_bytes(oracle.search.encode(doc))
            bad = self.invoke(d, *selected, "--verify", receipt)
            self.assertEqual((bad.returncode, bad.stdout), (1, b""))
