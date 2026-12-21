"""Mutations are consumed only by the validator and are never executed."""

import json
import os
from pathlib import Path
import sys
import tempfile
from types import SimpleNamespace
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import validate as v  # noqa: E402

m = v.linked


def flip(raw, at, bit):
    buf = bytearray(raw)
    buf[at + bit // 8] ^= 1 << (bit % 8)
    return bytes(buf)


class Signed(unittest.TestCase):
    def test_precedence_and_exact_boundaries(self):
        for a, b, expected in [
            (v.LO, 1, 2),
            (v.HI, -1, 2),
            (v.LO, 0, 8),
            (-1, v.HI, 8),
            (v.HI, v.LO, 2),
        ]:
            self.assertEqual(v.oracle(a, b)[0]["status"]["code"], expected)
        for a, b, n in [
            (v.LO, v.LO, 0),
            (v.HI, 0, v.HI),
            (v.LO, -1, v.HI),
            (v.LO + 1, 0, v.HI),
        ]:
            self.assertEqual(v.oracle(a, b)[1], f"ok|{n}\n".encode())
        for a in (True, v.HI + 1, v.LO - 1):
            with self.assertRaises(ValueError):
                v.oracle(a, 0)

    def test_archive(self):
        d = json.loads((v.HERE / "local.json").read_bytes())
        self.assertEqual(d["files"]["distance.spx"], v.SOURCE)
        self.assertEqual(d["files"]["graph.json"], v.GRAPH)
        self.assertEqual(d["machine"]["body"], m.BODY)
        self.assertEqual(len(d["cases"]), 49)
        for row, (a, b) in zip(d["cases"], v.CASES, strict=True):
            self.assertEqual((row["a"], row["b"]), (str(a), str(b)))
            self.assertEqual(row["result"], v.oracle(a, b)[1].decode().strip())


class Linked(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.args = SimpleNamespace(
            helper=Path(os.environ["HELPER"]),
            lean=Path(os.environ["LEAN"]),
            clang=Path("/usr/bin/clang"),
            scratch=Path(os.environ["TMPDIR"]),
            verify=None,
        )
        with tempfile.TemporaryDirectory(dir=cls.args.scratch) as root:
            cls.revision, cls.raw = v.build(cls.args, Path(root))

    def test_complete_frame_outcomes(self):
        proof = m.prove(self.raw)
        archived = json.loads((v.HERE / "local.json").read_bytes())
        self.assertEqual(proof, archived["machine"])
        self.assertEqual(archived["revision"], self.revision)
        self.assertEqual(archived["files"]["probe"], m.digest(self.raw))
        self.assertEqual(
            {k for k, p in proof["paths"].items() if p["published"]},
            {"negative", "nonnegative"},
        )
        self.assertEqual(
            set(proof["paths"]), {"depth", "sub", "neg", "negative", "nonnegative"}
        )

    def test_reject_link_drift(self):
        for raw in (
            self.raw[:-1],
            flip(self.raw, 4, 0),
            flip(self.raw, 33128 + 4 * 16 + 8, 2),
            flip(self.raw, 33416, 0),
            flip(self.raw, 33496, 0),
        ):
            with self.assertRaises(ValueError):
                m.extract(raw)

    def test_arithmetic_words_before_digest(self):
        # Exercise the live decoding and solver path, before the final
        # whole-body digest comparison. All 96 bit substitutions must fail.
        for at, case in [(0x56C, "sub"), (0x570, "sub"), (0x6C8, "negative")]:
            for bit in range(32):
                with self.subTest(offset=at, bit=bit), self.assertRaises(ValueError):
                    m.Distance(m.extract(flip(self.raw, at, bit)), case).prove()

    def test_control_status_and_publication_before_digest(self):
        for at, bit, case in [
            (0x504, 0, "depth"),  # invert depth gate
            (0x54C, 0, "negative"),  # publish wrong register
            (0x630, 0, "nonnegative"),  # corrupt restored depth
            (0x61C, 24, "negative"),  # wrong sign arm
            (0x644, 0, "neg"),  # reverse equality at minimum
            (0x5A4, 0, "sub"),  # redirect status call
            (0xBD0, 1, "neg"),  # wrong operation code
            (0xBE0, 0, "sub"),
            (0xBF0, 0, "depth"),
            (0xCCB, 0, "sub"),  # operation string
            (0xD1C, 0, "neg"),
        ]:
            with self.subTest(offset=at), self.assertRaises(ValueError):
                m.Distance(m.extract(flip(self.raw, at, bit)), case).prove()

    def test_replay_rejects_stale_bytes(self):
        with tempfile.TemporaryDirectory(dir=self.args.scratch) as root:
            path = Path(root) / "prior.json"
            path.write_bytes((v.HERE / "local.json").read_bytes() + b"\n")
            args = SimpleNamespace(**{**vars(self.args), "verify": path})
            with self.assertRaisesRegex(ValueError, "receipt mismatch"):
                v.study(args)


if __name__ == "__main__":
    unittest.main()
