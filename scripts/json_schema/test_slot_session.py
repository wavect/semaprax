"""Prepared slot mode shares the ordinary validation and publication boundary."""

import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from admission import Refusal
import validate_batch as batch

SCHEMAS = [b"{}", b"true"]
SETUP = b'{"schemas":["e30=","dHJ1ZQ=="]}\n'
READY = b'{"ready":["a","b"]}\n'
USE = b'{"use":["a","b"]}\n'
GOOD = b'{"rows":[[1,"0"],[0,"true"],[1,{"b64":"/w=="}]]}\n'


class Slots(unittest.TestCase):
    def test_lossless(self):
        docs = ['  {"x":0,"x":1.00} ', '"\\u0030"', '"🦉"', "", "\r\n"]
        self.assertEqual(
            batch._slot_rows(json.dumps({"rows": [[1, *docs]]}).encode(), SCHEMAS),
            [(b"true", doc.encode()) for doc in docs],
        )
        self.assertEqual(
            batch._slot_rows(GOOD, SCHEMAS),
            [(b"true", b"0"), (b"{}", b"true"), (b"true", b"\xff")],
        )

    def test_invalid_values_and_budgets(self):
        for rows in (
            [],
            [[]],
            [[0]],
            [[True, "0"]],
            [[2, "0"]],
            [[-1, "0"]],
            [[0, 0]],
            [[0, {"b64": "e31="}]],
            [[1, {"b64": "", "extra": 0}]],
            [[0, "\ud800"]],
            [[0, "🦉" * 1025]],
            [[0] + [""] * 32, [1, "0"]],
        ):
            with self.subTest(rows=repr(rows)[:50]), self.assertRaises(Refusal):
                batch._slot_rows(json.dumps(dict(rows=rows)).encode(), SCHEMAS)
        with self.assertRaises(Refusal):
            batch._slot_rows(b'{"rows":[],"rows":[[0,"1"]]}', SCHEMAS)
        self.assertEqual(
            len(
                batch._slot_rows(
                    json.dumps(dict(rows=[[0] + ["x" * 4096] * 32])).encode(), SCHEMAS
                )
            ),
            32,
        )

    def invoke(self, tail, refusal=None):
        output = io.BytesIO()

        class Session:
            def __init__(self, schema):
                self.report = {"binding": "a" if schema == b"{}" else "b"}

            def check(self):
                pass

            def run(self, docs):
                return [[0]] * len(docs)

        with (
            tempfile.TemporaryDirectory() as root,
            patch.object(
                batch.diagnostic_batch, "mixed_packet", return_value=b"packet\n"
            ),
            patch.object(
                batch.diagnostic_batch, "expand_mixed", return_value=b"{}\n" * 3
            ),
        ):
            try:
                batch._handshake(
                    io.BytesIO(SETUP + tail),
                    output,
                    lambda s, w: Session(s),
                    Path(root),
                    True,
                    slots=True,
                )
            except Refusal as exc:
                self.assertEqual(exc.code, refusal)
            else:
                self.assertIsNone(refusal)
        return output.getvalue()

    def test_confirmation_and_publication(self):
        for wrong in (
            b"",
            b'{"use":["b","a"]}\n',
            b'{"use":["a"]}\n',
            b'{"use":["a","a"]}\n',
            GOOD,
        ):
            self.assertEqual(self.invoke(wrong, "stale"), READY)
        self.assertEqual(
            self.invoke(USE + GOOD + b'{"rows":[[3,""]]}\n' + GOOD, "schema-reference"),
            READY + b"packet\n",
        )
        self.assertEqual(self.invoke(USE + GOOD[:-1], "request-size"), READY)
        self.assertEqual(
            self.invoke(USE + GOOD * 129, "session-size"), READY + b"packet\n" * 128
        )
        self.assertEqual(self.invoke(USE + GOOD), READY + b"packet\n")
