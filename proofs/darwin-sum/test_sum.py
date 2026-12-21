"""Local focused tests for the pinned Darwin arm64 image and replay protocol."""

import json
import os
from pathlib import Path
import struct
import sys
import tempfile
from types import SimpleNamespace
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import validate as study


class Corpus(unittest.TestCase):
    def test_oracle_and_boundary(self):
        for n in study.CASES:
            with self.subTest(n=n):
                source = study.source(n)
                self.assertEqual(source.count(f"sum({n})".encode()), 1)
                expected, wire = study.oracle(n)
                self.assertEqual(wire[0], 0 if n < 255 else 73)
                if n < 255:
                    self.assertEqual(int(expected["value"]), sum(range(n + 1)))
                else:
                    self.assertEqual(expected["kind"], "call_depth_exceeded")
        for bad in (True, "1", -1, 63, 65536):
            with self.assertRaisesRegex(ValueError, "unsupported case"):
                study.source(bad)

    def test_archived_observations(self):
        raw = (study.HERE / "local.json").read_bytes()
        doc = json.loads(raw)
        self.assertEqual(study.replay(doc, raw), raw)
        self.assertEqual(doc["tools"]["validation"]["Sum.lean"], study.LEAN)
        self.assertFalse(doc["whole_backend_proved"])
        self.assertEqual(doc["authority"], "none")
        for n, row in zip(study.CASES, doc["cases"], strict=True):
            with self.subTest(n=n):
                expected, (code, out, err) = study.oracle(n)
                self.assertEqual(row["n"], n)
                self.assertEqual(
                    row["interpreter"]["source"], study.review.digest(study.source(n))
                )
                self.assertEqual(row["interpreter"]["outcome"], expected)
                self.assertEqual(
                    (row["exit"], row["stdout"].encode(), row["stderr"].encode()),
                    (code, out, err),
                )
                linked = row["linked"]
                if n:
                    self.assertEqual(linked["exit"], code)
                    self.assertEqual(
                        [p["case"] for p in linked["paths"]],
                        ["ceiling", "base", "step", "propagate", "entry"],
                    )
                    self.assertEqual(
                        linked["checked_add"]["words"], [0xAB0802A8, 0x54000747]
                    )
                else:
                    self.assertIsNone(linked)

    def test_stale_evidence(self):
        raw = (study.HERE / "local.json").read_bytes()
        for prior in (
            b"",
            raw[:-1],
            raw + b" ",
            raw.replace(b"2080", b"2079"),
            raw.replace(b"depth", b"fault"),
        ):
            with self.assertRaisesRegex(ValueError, "receipt drift"):
                study.replay(json.loads(raw), prior)


class Linked(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        study.prove_body.tool_ids()
        import summation

        cls.prover = summation
        args = SimpleNamespace(
            compiler=Path(os.environ["SPX"]), clang=Path("/usr/bin/clang")
        )
        with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as tmp:
            work = Path(tmp).resolve()
            data = study.source(64)
            (work / "probe.spx").write_bytes(data)
            _, cls.raw = study.build(args, work, data)
        cls.image = study.macho.parse(cls.raw)
        cls.helper = cls.image.symbols[summation.HELPER]

    def mutate(self, delta, mask):
        # Alter a copy of the linked text only in memory. Never run modified bytes.
        image = self.image
        pc = self.helper + delta
        word = image.word(pc)
        start, end, offset = image._code[0]
        self.assertTrue(start <= pc < end)
        copy = bytearray(self.raw)
        struct.pack_into("<I", copy, offset + pc - start, word ^ mask)
        changed = study.macho.parse(bytes(copy))
        self.assertEqual(changed.word(pc), word ^ mask)
        with self.assertRaises(ValueError):
            self.prover.verify(changed, 64)

    def test_fresh_image_and_entry(self):
        result = self.prover.verify(self.image, 64)
        self.assertEqual(result["checked_add"]["offset"], 0xE4)
        with self.assertRaisesRegex(ValueError, "wrong x1 argument"):
            self.prover.verify(self.image, 63)

    def test_arithmetic_words(self):
        # Reject every bit flip in opcode, width, register, shift, target or condition.
        for delta in (0xE4, 0xE8):
            for bit in range(32):
                with self.subTest(delta=delta, bit=bit):
                    self.mutate(delta, 1 << bit)

    def test_overflow_status(self):
        # Change arithmetic domain address, then redirect status submission.
        self.mutate(0xF8, 1 << 10)
        self.mutate(0x11C, 1)

    def test_child_return_and_publication(self):
        for delta, mask in (
            (0xC8, 1 << 10),  # decrement
            (0xD8, 1),  # recursive call target
            (0xDC, 1 << 24),  # child status predicate
            (0xE0, 1 << 10),  # result slot
            (0x1E0, 1 << 10),  # depth restoration
            (0x80, 1),  # published register
        ):
            with self.subTest(delta=delta):
                self.mutate(delta, mask)


if __name__ == "__main__":
    unittest.main()
