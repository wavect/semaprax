"""Diagnostic packet custody, hostile input, and offline rendering."""

from copy import deepcopy
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import diagnostics as d
from admission import Refusal
from table import STANDARD, digest, encode, pack


def report():
    value = dict(
        protocol="semaprax.schema.v5",
        schema=digest(b"schema"),
        source=digest(b"source"),
        integer=digest(b"integer"),
        support={
            "decimal_value.spx": digest(b"decimal"),
            "equality.spx": digest(b"equality"),
        },
        errors=deepcopy(STANDARD) + [["type", "/type"]],
    )
    return dict(value, binding=digest(encode(value)))


class Diagnostics(unittest.TestCase):
    def setUp(self):
        self.report = report()
        self.binding = self.report["binding"]
        self.document = b'{"secret":1}'
        self.words = [3 * 4096 + 10, 0]

    def test_roundtrip_and_privacy(self):
        raw = d.packet(self.report, self.document, self.words)
        self.assertNotIn(b"secret", raw)
        result = json.loads(d.expand(raw, self.report, self.binding, self.document))
        self.assertEqual(result["errors"][0]["instancePath"], "/secret")
        self.assertEqual(result["errors"][0]["offset"], 10)
        self.assertFalse(result["truncated"])
        self.assertEqual(
            json.loads(
                d.expand(
                    d.packet(self.report, self.document, [0]),
                    self.report,
                    self.binding,
                    self.document,
                )
            )["errors"],
            [],
        )

    def test_special_and_truncation(self):
        for word in (1, 2):
            raw = d.packet(self.report, b"invalid", [word, 0])
            self.assertIsNone(
                json.loads(d.expand(raw, self.report, self.binding, b"invalid"))[
                    "errors"
                ][0]["offset"]
            )
        raw = d.packet(self.report, self.document, [self.words[0]] * 65)
        self.assertTrue(
            json.loads(d.expand(raw, self.report, self.binding, self.document))[
                "truncated"
            ]
        )

    def test_hostile(self):
        for words in (
            [],
            [True, 0],
            [1, 2, 0],
            [0, 0],
            [3 * 4096 + 2, 0],
            [99999999, 0],
            [self.words[0]] * 64 + [99999999],
            [self.words[0]] * 64,
        ):
            with self.subTest(words=words), self.assertRaises(Refusal):
                d.packet(self.report, self.document, words)
        raw = d.packet(self.report, self.document, self.words)
        for bad in (raw[:-1], raw + b" ", b"[]", b"\xff", b" " * (d.LIMIT + 1)):
            with self.subTest(bad=bad[:20]), self.assertRaises(Refusal):
                d.expand(bad, self.report, self.binding, self.document)
        with self.assertRaises(Refusal):
            d.expand(raw, self.report, self.binding, b"{}")
        with self.assertRaises(Refusal):
            d.expand(raw, self.report, digest(b"other"), self.document)
        altered = deepcopy(self.report)
        altered["errors"][3][1] = "/changed"
        with self.assertRaises(Refusal):
            d.expand(raw, altered, self.binding, self.document)

    def test_exact_limit_and_unsupported_reports(self):
        raw = d.packet(self.report, self.document, [self.words[0]] * 64 + [0])
        data = json.loads(d.expand(raw, self.report, self.binding, self.document))
        self.assertEqual(len(data["errors"]), 64)
        self.assertFalse(data["truncated"])
        for doc in (b"{", b'{"a":0,"a":1}', b"1" * 4097):
            with self.assertRaises(Refusal):
                d.packet(self.report, doc, [0])
        for field in ("protocol", "errors"):
            altered = deepcopy(self.report)
            del altered["binding"]
            if field == "protocol":
                altered["protocol"] = "semaprax.schema.v4"
            else:
                altered["errors"][3] = ["unknown", "/unknown"]
            altered["binding"] = digest(encode(altered))
            with self.assertRaises(Refusal):
                d.packet(altered, self.document, self.words)

    def test_cli(self):
        raw = d.packet(self.report, self.document, self.words)
        with tempfile.TemporaryDirectory() as directory:
            table = Path(directory) / "table"
            document = Path(directory) / "document"
            table.write_bytes(pack(self.report))
            document.write_bytes(self.document)
            result = subprocess.run(
                [
                    sys.executable,
                    "-B",
                    "-I",
                    d.__file__,
                    "--table",
                    str(table),
                    "--binding",
                    self.binding,
                    "--document",
                    str(document),
                ],
                input=raw,
                capture_output=True,
                timeout=10,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(
                result.stdout, d.expand(raw, self.report, self.binding, self.document)
            )
