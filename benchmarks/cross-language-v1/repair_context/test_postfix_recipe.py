import json
import unittest

from postfix_recipe import Refusal, pack, unpack
from postfix_trace import trace
from test_postfix_trace import SOURCE, GENERATED


class Recipe(unittest.TestCase):
    def test_round_trip(self):
        wire = pack(SOURCE, GENERATED)
        source, generated, full = unpack(wire)
        self.assertEqual((source, generated), (SOURCE, GENERATED))
        self.assertEqual(full, trace(SOURCE, GENERATED))
        self.assertEqual(unpack(wire, full["binding"]), (source, generated, full))
        self.assertEqual(pack(source, generated), wire)

    def test_tampering_and_noncanonical(self):
        wire = pack(SOURCE, GENERATED)
        doc = json.loads(wire)
        cases = [
            wire[:-1],
            wire + b"\n",
            b" " + wire,
            wire.replace(b'"source":', b'"source":"5",' + b'"source":'),
            json.dumps(dict(doc, extra=True), sort_keys=True, separators=(",", ":")).encode()
            + b"\n",
            wire.replace(b"5 4 -", b"5 3 -"),
            wire.replace(b"semaprax.postfix-recipe.v1", b"semaprax.postfix-recipe.v2"),
        ]
        for value in cases:
            with self.subTest(value=value), self.assertRaises(Refusal):
                unpack(value)
        with self.assertRaises(Refusal):
            unpack(wire, "0" * 64)
        with self.assertRaises(Refusal):
            pack(SOURCE, GENERATED.replace(b"v0 - v1", b"v1 - v0"))
        with self.assertRaises(Refusal):
            unpack(b"x" * 2049)

    def test_whitespace_changes_binding(self):
        a, b = pack(SOURCE, GENERATED), pack(SOURCE + b" ", GENERATED)
        self.assertNotEqual(json.loads(a)["binding"], json.loads(b)["binding"])
        self.assertEqual(unpack(b)[0], SOURCE + b" ")


if __name__ == "__main__":
    unittest.main()
