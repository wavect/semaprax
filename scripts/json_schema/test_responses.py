"""Lossless sparse batches and the limits of checking a binding without the table."""

from copy import deepcopy
import json
from pathlib import Path
import subprocess
import sys
import unittest

import generate as g
import responses as r
from table import STANDARD


def report(rows, protocol="semaprax.schema.v2"):
    data = dict(
        protocol=protocol,
        schema=g.digest(b"schema"),
        source=g.digest(b"source"),
        integer=g.digest(b"integer"),
        errors=deepcopy(STANDARD) + rows,
    )
    return dict(data, binding=g.digest(g.encode(data)))


def ordinary(doc, codes):
    return b"".join(g.encode(g.explain(doc, doc["binding"], i)) for i in codes)


class Responses(unittest.TestCase):
    def setUp(self):
        self.doc = report(
            [
                ["minimum", "/properties/α~0~1/minimum"],
                ["false", ""],
                ["integer", "/type"],
                ["type", "/properties/private/type"],
                ["required", "/required/0"],
            ]
        )
        self.binding = self.doc["binding"]
        self.codes = [0, 7, 3, 5, 1, 7, 2, 4, 0]
        self.raw = r.sparse(self.doc, self.codes)

    def test_lossless(self):
        self.assertEqual(self.raw.count(self.binding.encode()), 1)
        self.assertNotIn(b"private", self.raw)
        self.assertEqual(
            json.loads(self.raw),
            [
                r.WIRE,
                self.binding,
                self.codes,
                [
                    "/properties/α~0~1/minimum",
                    ["false", ""],
                    ["integer", "/type"],
                    ["required", "/required/0"],
                ],
            ],
        )
        for doc in (self.doc, report(self.doc["errors"][3:], "semaprax.schema.v1")):
            for codes in ([0], [1, 2, 0], [7] * 256, self.codes):
                raw = r.sparse(doc, codes)
                for full in (None, doc):
                    self.assertEqual(
                        r.expand(raw, doc["binding"], full), ordinary(doc, codes)
                    )
        self.assertEqual(json.loads(r.sparse(self.doc, [2, 0, 1]))[-1], [])

    def test_untrusted_display_and_verified_mapping(self):
        packet = json.loads(self.raw)
        packet[-1][0] = "/maximum"
        forged = g.encode(packet)
        self.assertNotEqual(
            r.expand(forged, self.binding), ordinary(self.doc, self.codes)
        )
        with self.assertRaises(g.Refusal) as failure:
            r.expand(forged, self.binding, self.doc)
        self.assertEqual(failure.exception.code, "mismatch")
        changed = deepcopy(self.doc)
        changed["errors"][6][1] = "/unobserved/type"
        with self.assertRaises(g.Refusal):
            r.sparse(changed, self.codes)
        with self.assertRaises(g.Refusal):
            r.expand(self.raw, self.binding, changed)
        with self.assertRaises(g.Refusal):
            r.expand(self.raw, g.digest(b"other"))
        # Bare transport has no complete table size. Verification checks the code.
        packet[2] = [99999]
        packet[3] = ["/type"]
        with self.assertRaises(g.Refusal):
            r.expand(g.encode(packet), self.binding, self.doc)

    def test_bad_batches(self):
        for codes in (None, [], [0] * 257, [True], [-1], [1.0], ["2"], [100000]):
            with self.subTest(codes=codes):
                with self.assertRaises(g.Refusal):
                    r.sparse(self.doc, codes)
                with self.assertRaises(g.Refusal):
                    r.expand(g.encode([r.WIRE, self.binding, codes, []]), self.binding)
        with self.assertRaises(g.Refusal):
            r.sparse(self.doc, [len(self.doc["errors"])])

    def test_malformed_packets(self):
        for raw in (
            b"",
            b"[",
            b"[]",
            b"\xff",
            self.raw[:-1],
            self.raw + b"\n",
            self.raw * 2,
            b"[" * 1500 + b"]" * 1500,
            b" " * (r.LIMIT + 1),
            self.raw.replace(b"spx.responses.1", b"spx.responses.2"),
            self.raw.replace(b"sha256:", b"digest:"),
            self.raw.replace(b"0,7", b"-0,7"),
        ):
            with self.assertRaises(g.Refusal):
                r.expand(raw, self.binding)
        for entries in (
            None,
            [],
            {},
            ["/type", "/extra"],
            [False],
            ["/"],
            ["type"],
            ["/a~2/type"],
            ["/~"],
            ["/\ud800/type"],
            [["type", "/type"]],
            [["type", 1]],
            [["", ""]],
            [["type"]],
            [["bad rule", "/type"]],
            [["integer", "/type", "extra"]],
            ["/" + "a" * 16384 + "/type"],
        ):
            with self.subTest(entries=entries), self.assertRaises(g.Refusal):
                r.expand(g.encode([r.WIRE, self.binding, [3], entries]), self.binding)

    def test_cli(self):
        def run(mode, raw, *codes, binding=self.binding, ok=True):
            result = subprocess.run(
                [
                    sys.executable,
                    "-B",
                    "-I",
                    Path(r.__file__),
                    mode,
                    binding,
                    *map(str, codes),
                ],
                input=raw,
                capture_output=True,
                timeout=10,
            )
            self.assertEqual(result.returncode, 0 if ok else 1, result.stderr)
            if ok:
                self.assertEqual(result.stderr, b"")
            else:
                self.assertEqual(result.stdout, b"")
                self.assertIn("error", json.loads(result.stderr))
            return result.stdout

        table = g.pack(self.doc)
        raw = run("sparse", table, *self.codes)
        self.assertEqual(raw, self.raw)
        self.assertEqual(run("expand", raw), ordinary(self.doc, self.codes))
        self.assertEqual(run("verify", raw + table), ordinary(self.doc, self.codes))
        run("verify", raw, ok=False)
        run("verify", raw.replace(b"minimum", b"maximum") + table, ok=False)
        run("expand", raw + table, ok=False)
        run("expand", raw, binding=g.digest(b"stale"), ok=False)
        run("sparse", table, ok=False)
        run("sparse", table, "01", ok=False)
        run("sparse", table, 8, ok=False)
        run("sparse", table + b" ", 0, ok=False)
