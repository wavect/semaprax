"""Cohort order, canonical transfer and exact diagnostic round trips."""

from copy import deepcopy
import json
import unittest

from admission import Refusal
from diagnostic_batch import (
    batch,
    documents_digest,
    expand_batch,
    mixed_packet,
    expand_mixed,
)
from diagnostics import expand, packet
from table import encode, digest
from test_diagnostics import report


class Batch(unittest.TestCase):
    def setUp(self):
        self.report = report()
        self.pin = self.report["binding"]
        self.docs = [b"0", b'{"a": 2}', b"3", b"bad"]
        self.words = [[0], [3 * 4096 + 6, 0], [3 * 4096] * 65, [1, 0]]
        self.raw = batch(self.report, self.docs, self.words)

    def test_exact_and_ordered(self):
        expected = b"".join(
            expand(packet(self.report, doc, words), self.report, self.pin, doc)
            for doc, words in zip(self.docs, self.words)
        )
        self.assertEqual(
            expand_batch(self.raw, self.report, self.pin, self.docs), expected
        )
        self.assertNotEqual(
            documents_digest([b"1", b"23"]), documents_digest([b"12", b"3"])
        )
        self.assertTrue(json.loads(expected.splitlines()[2])["truncated"])

    def test_batch_refusals(self):
        for docs in (
            [],
            self.docs[::-1],
            self.docs[:2],
            [b"0"] * 33,
            [b" " * 4097],
            [None],
        ):
            with self.subTest(docs=len(docs)), self.assertRaises(Refusal):
                expand_batch(self.raw, self.report, self.pin, docs)
        for entries in (
            [],
            [None] * 4,
            [[True, []]] * 4,
            [[False, [True]]] * 4,
            [[False, [0]]] * 4,
        ):
            bad = deepcopy(json.loads(self.raw))
            bad[3] = entries
            with self.assertRaises(Refusal):
                expand_batch(encode(bad), self.report, self.pin, self.docs)
        for raw in (self.raw + b" ", self.raw[:-1], b"null", b"[]"):
            with self.assertRaises(Refusal):
                expand_batch(raw, self.report, self.pin, self.docs)
        with self.assertRaises(Refusal):
            batch(self.report, self.docs, self.words[:-1])

    def test_mixed_schema_pins_and_framing(self):
        other = deepcopy(self.report)
        del other["binding"]
        other["schema"] = digest(b"second")
        other["binding"] = digest(encode(other))
        a = (self.report, self.pin, b"1")
        b = (other, other["binding"], b"1")
        inputs = [a, b]
        results = [[0], [3 * 4096, 0]]
        raw = mixed_packet(inputs, results)
        expected = b"".join(
            expand(packet(r, doc, words), r, p, doc)
            for (r, p, doc), words in zip(inputs, results)
        )
        self.assertEqual(expand_mixed(raw, inputs), expected)
        for bad in (
            [a],
            [b, a],
            [a, a],
            [a, (other, self.pin, b"1")],
            [a, (other, b[1], b"1 ")],
            [a] * 65,
            [],
        ):
            with self.assertRaises(Refusal):
                expand_mixed(raw, bad)
        parsed = json.loads(raw)
        parsed[-1].pop()
        with self.assertRaises(Refusal):
            expand_mixed(encode(parsed), inputs)
        with self.assertRaises(Refusal):
            mixed_packet(inputs, results[:1])
