"""Byte offsets and strict admission for JSON instance pointers."""

import unittest

from admission import Refusal
from instance_paths import locations


class InstancePaths(unittest.TestCase):
    def test_offsets_and_escaping(self):
        raw = ' {"é/~": [ -0.10e+999, {"\\uD83D\\uDE00":true}], "":null } '.encode()
        self.assertEqual(
            locations(raw),
            {
                raw.index(b"{"): "",
                raw.index(b'"'): "/é~1~0",
                raw.index(b"["): "/é~1~0",
                raw.index(b"-"): "/é~1~0/0",
                raw.index(b"{", 2): "/é~1~0/1",
                raw.index(b'"\\uD'): "/é~1~0/1/😀",
                raw.index(b"true"): "/é~1~0/1/😀",
                raw.index(b'""'): "/",
                raw.index(b"null"): "/",
            },
        )

    def test_boundaries(self):
        self.assertEqual(locations(b"[" * 32 + b"0" + b"]" * 32)[32], "/0" * 32)
        self.assertEqual(locations(b"0" + b" " * 4095), {0: ""})

    def test_refusals(self):
        cases = [
            (b"0" + b" " * 4096, "input-size"),
            (b"[" * 33 + b"0" + b"]" * 33, "invalid-json"),
            (rb'{"a":1,"\u0061":2}', "duplicate-key"),
        ]
        cases += [
            (raw, "invalid-json")
            for raw in (
                b"",
                b"\xff",
                b'"\\ud800"',
                b'"\\x00"',
                b'"\x00"',
                b"01",
                b"1e",
                b"true false",
                b"[1,]",
                b'{"a":1,}',
                b"NaN",
            )
        ]
        for raw, code in cases:
            with self.subTest(raw=raw), self.assertRaises(Refusal) as error:
                locations(raw)
            self.assertEqual(error.exception.code, code)
            self.assertEqual(error.exception.path, "")


if __name__ == "__main__":
    unittest.main()
