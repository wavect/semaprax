"""Installed CLI coverage for single-source result ambiguity audits."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import refinement
from test_prove_live import source

SPX = os.environ.get("SPX")


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and local z3-solver required",
)
class Installed(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.work = Path(directory.name).resolve()
        self.file = self.work / "source.spx"

    def run_audit(self, text, code, *options):
        self.file.write_text(text, encoding="utf-8")
        proc = subprocess.run(
            [
                sys.executable,
                "-B",
                "-I",
                refinement.__file__,
                "--compiler",
                SPX,
                "--scratch",
                str(self.work),
                "--source",
                str(self.file),
                "--root",
                "rates.rate",
                *map(str, options),
            ],
            capture_output=True,
            timeout=60,
        )
        self.assertEqual(proc.returncode, code, proc.stderr or proc.stdout[:300])
        if code == 2:
            self.assertFalse(proc.stdout)
            self.assertTrue(proc.stderr)
            return None
        self.assertFalse(proc.stderr)
        return json.loads(proc.stdout)

    def test_unique_and_ambiguous_examples(self):
        unique = source()
        self.assertEqual(self.run_audit(unique, 0)["status"], "unique")
        weak = source(("x >= 0",), ("result >= 0",), "0")
        report = self.run_audit(weak, 3)
        self.assertEqual(report["status"], "ambiguous")
        self.assertEqual(report["query"]["status"], "sat")
        example = self.run_audit(weak, 3, "--arg", "1", "--answer", "2")
        self.assertEqual(example["proposal"], {"arguments": ["1"], "value": "2"})
        self.assertEqual(example["query"]["checks"]["actual"], "0")
        self.assertEqual(
            self.run_audit(weak, 4, "--arg", "1", "--answer", "0")["status"],
            "not_a_witness",
        )
        guarded = self.run_audit(weak, 4, "--arg=-1", "--answer", "2")
        self.assertEqual(guarded["status"], "not_a_witness")
        self.assertFalse(guarded["query"]["checks"]["admitted"])

    def test_bitwise_helper_unique_and_demonstrated_ambiguity(self):
        helper = '\n@id("rates.mask")\nfn mask(v: i64) -> i64 { i64_bit_and(v, 255) }\n'
        exact = source((), ("result == invert(x)",), "invert(x)")
        exact += (
            '\n@id("rates.invert")\nfn invert(v: i64) -> i64 { i64_bit_xor(v, -1) }\n'
        )
        unique = self.run_audit(exact, 0, "--bitwise")
        self.assertEqual(unique["status"], "unique")
        self.assertEqual(unique["profile"], "pure-bool-i64-calls-bitwise.v1")
        weak = source((), ("result >= 0 && result <= 255",), "mask(x)") + helper
        report = self.run_audit(
            weak, 3, "--bitwise", "--arg", "0", "--answer", "1", "--demonstrate"
        )
        self.assertEqual(report["status"], "ambiguous")
        self.assertEqual(report["profile"], "pure-bool-i64-calls-bitwise.v1")
        self.assertEqual(report["query"]["checks"]["actual"], "0")
        self.assertEqual(report["second"]["proof"]["status"], "proved")
        self.assertEqual(
            report["second"]["observation"]["evidence"]["outcome"]["value"], "1"
        )
        self.assertEqual(self.file.read_bytes(), weak.encode())
        self.assertEqual(
            report["snapshot"]["dependencies"],
            report["second"]["snapshot"]["dependencies"],
        )

    def test_bitwise_nested_helper_shift_fault(self):
        text = source((), ("result == 0 || shifted(result) == 1",), "0")
        text += '\n@id("rates.shifted")\nfn shifted(v: i64) -> i64 { i64_shl(1, v) }\n'
        report = self.run_audit(text, 4, "--bitwise", "--arg", "0", "--answer", "64")
        self.assertEqual(report["profile"], "pure-bool-i64-calls-bitwise.v1")
        self.assertEqual(report["status"], "not_a_witness")
        check = report["query"]["checks"]["check"]
        self.assertEqual(check["status"], "fault")
        self.assertEqual(check["domain_id"], "semaprax.convert.v1")
        self.assertEqual(check["code"], 1)
        self.assertEqual(check["failure"]["function"], "rates.shifted")

    def test_boolean_and_scalar_validation(self):
        boolean = source((), ("result == false || result == true",), "false").replace(
            "x: i64) -> i64", "x: bool) -> bool"
        )
        report = self.run_audit(boolean, 3, "--arg", "true", "--answer", "true")
        self.assertEqual(
            report["signature"], {"parameters": ["bool"], "result": "bool"}
        )
        for options in (
            ("--arg", "True", "--answer", "true"),
            ("--arg", "true", "--answer", "1"),
            ("--answer", "true"),
            ("--arg", "true", "--arg", "false", "--answer", "true"),
            ("--arg", "true"),
        ):
            with self.subTest(options=options):
                self.run_audit(boolean, 2, *options)
        integer = source()
        for options in (
            ("--arg", "9223372036854775808", "--answer", "0"),
            ("--arg", "0", "--answer=-9223372036854775809"),
            ("--arg", "01", "--answer", "0"),
        ):
            with self.subTest(options=options):
                self.run_audit(integer, 2, *options)

    def test_missing_postcondition_and_receipt(self):
        missing = self.run_audit(source(ensures=()), 4)
        self.assertEqual(missing["status"], "incomplete")
        self.assertIsNone(missing["query"])
        text = source()
        doc = self.run_audit(text, 0)
        receipt = self.work / "receipt.json"
        receipt.write_bytes(refinement.review.encode(doc))
        self.assertEqual(
            self.run_audit(text, 0, "--verify", receipt)["status"], "unique"
        )
        self.run_audit(text + "\n", 2, "--verify", receipt)
        receipt.write_bytes(receipt.read_bytes() + b" ")
        self.run_audit(text, 2, "--verify", receipt)

    def test_conflicting_modes(self):
        for options in (
            ("--calls",),
            ("--before", self.file),
            ("--after", self.file),
            ("--equivalent",),
            ("--same-return",),
            ("--require-unique",),
        ):
            with self.subTest(options=options):
                self.run_audit(source(), 2, *options)

    def test_second_body_and_receipt_scope(self):
        weak = source(("x >= 0",), ("result >= x",), "x")
        flags = ("--arg", "4", "--answer", "9", "--demonstrate")
        doc = self.run_audit(weak, 3, *flags)
        self.assertEqual(self.file.read_bytes(), weak.encode())
        second = doc["second"]
        self.assertEqual(second["proof"]["status"], "proved")
        self.assertEqual(second["changed_elsewhere"], "unsat")
        self.assertEqual(second["observation"]["evidence"]["outcome"]["value"], "9")
        self.assertEqual(
            doc["query"]["observation"]["evidence"]["outcome"]["value"], "4"
        )
        data = weak.encode()
        for edit in reversed(second["edits"]):
            i = edit["offset"]
            data = data[:i] + edit["insert"].encode() + data[i:]
        self.assertEqual(refinement.review.digest(data), second["snapshot"]["source"])
        receipt = self.work / "receipt.json"
        receipt.write_bytes(refinement.review.encode(doc))
        brief = self.run_audit(
            weak, 3, *flags, "--verify", receipt, "--max-bytes", "1024"
        )
        self.assertEqual(brief["second"], second["snapshot"]["source"])
        size = len(refinement.review.encode(brief))
        self.assertEqual(refinement.render(doc, size), refinement.review.encode(brief))
        with self.assertRaises(ValueError):
            refinement.render(doc, size - 1)
        self.run_audit(weak, 2, *flags[:-1], "--verify", receipt)
        self.run_audit(
            weak, 2, "--arg", "5", "--answer", "9", "--demonstrate", "--verify", receipt
        )

    def test_compact_and_crlf_demonstrations(self):
        original = source(("x >= 0",), ("result >= x",), "x")
        self.file.write_bytes(original.encode())
        subprocess.run([SPX, "fmt", "--compact", self.file], check=True, timeout=60)
        compact = self.file.read_bytes().decode()
        self.assertNotEqual(original, compact)
        crlf = original.replace("\n", "\r\n")
        for text in (compact, crlf):
            with self.subTest(compact=text == compact):
                flags = ("--arg", "4", "--answer", "9", "--demonstrate")
                report = self.run_audit(text, 3, *flags)
                self.assertEqual(report["second"]["proof"]["status"], "proved")
                data = text.encode()
                for edit in reversed(report["second"]["edits"]):
                    offset = edit["offset"]
                    data = data[:offset] + edit["insert"].encode() + data[offset:]
                self.assertEqual(
                    refinement.review.digest(data),
                    report["second"]["snapshot"]["source"],
                )
                receipt = self.work / "format-receipt.json"
                receipt.write_bytes(refinement.review.encode(report))
                self.run_audit(text, 3, *flags, "--verify", receipt)

    def test_nested_hypothetical_arithmetic_fault(self):
        text = source((), ("result == 1 || inverse(result) == 0",), "1")
        text += '\n@id("rates.inverse")\nfn inverse(v: i64) -> i64 { 1 / v }\n'
        report = self.run_audit(text, 4, "--arg", "0", "--answer", "0")
        self.assertEqual(report["status"], "not_a_witness")
        check = report["query"]["checks"]["check"]
        self.assertEqual(check["status"], "fault")
        self.assertEqual(check["failure"]["function"], "rates.inverse")
        self.assertEqual(check["failure"]["phase"], "body")

    def test_selected_cycle_cannot_prove_uniqueness(self):
        recursive = source((), ("result == 0",), "rate(x)")
        doc = self.run_audit(recursive, 4)
        self.assertEqual(
            doc["snapshot"]["dependencies"]["cycle"], ["rates.rate", "rates.rate"]
        )
        self.assertEqual(doc["proof"]["reason"], "recursive dependency")
        self.assertIsNone(doc["query"])

    def test_unrelated_cycle_is_out_of_scope(self):
        other = (
            source() + '\n@id("other.loop")\nfn looped(x: i64) -> i64 { looped(x) }\n'
        )
        doc = self.run_audit(other, 0)
        self.assertEqual(doc["snapshot"]["dependencies"]["edges"], {"rates.rate": []})
