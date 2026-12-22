"""Perturb bytes only in memory. Never execute the modified images."""

import json
import os
from pathlib import Path
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import validate as v  # noqa: E402

m = v.linked


def flip(raw, at, bit):
    buf = bytearray(raw)
    buf[at + bit // 8] ^= 1 << (bit % 8)
    return bytes(buf)


class Signed(unittest.TestCase):
    def test_exact_boundaries(self):
        for a, b, expected in [(0, 0, 4), (v.LO, 0, 4), (v.LO, -1, 5)]:
            self.assertEqual(v.oracle(a, b)[0]["status"]["code"], expected)
        for a, b, n in [
            (v.LO, 1, v.LO),
            (v.LO, v.LO, 1),
            (v.LO + 1, -1, v.HI),
            (v.HI, v.LO, 0),
            (v.HI, 3, 3074457345618258602),
            (v.LO, 3, -3074457345618258602),
            (7, 3, 2),
            (-7, 3, -2),
            (7, -3, -2),
            (-7, -3, 2),
        ]:
            self.assertEqual(v.oracle(a, b)[1], f"ok|{n}\n".encode())
        for a in (True, v.HI + 1, v.LO - 1):
            with self.assertRaises(ValueError):
                v.oracle(a, 0)

    def test_archive(self):
        d = json.loads((v.HERE / "local.json").read_bytes())
        self.assertEqual(d["files"]["division.spx"], v.SOURCE)
        self.assertEqual(d["files"]["graph.json"], v.GRAPH)
        self.assertEqual(d["files"]["probe"], m.IMAGE)
        self.assertEqual(d["machine"]["body"], m.BODY)
        self.assertEqual(len(d["cases"]), 121)
        for row, (a, b) in zip(d["cases"], v.CASES, strict=True):
            self.assertEqual((row["a"], row["b"]), (str(a), str(b)))
            self.assertEqual(row["result"], v.oracle(a, b)[1].decode().strip())
        self.assertEqual(len(d["native_depths"]), 12)
        for row, ((a, b), depth) in zip(d["native_depths"], v.DEPTHS, strict=True):
            self.assertEqual(
                (row["a"], row["b"], row["depth"]), (str(a), str(b), depth)
            )
            expected = (
                "semaprax.runtime.v1|1"
                if depth >= 256
                else v.oracle(a, b)[1].decode().strip()
            )
            self.assertEqual(row["result"], expected)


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
            cls.graph = (Path(root) / "graph.json").read_bytes()

    def test_complete_frame_outcomes(self):
        proof = m.prove(self.raw)
        archived = json.loads((v.HERE / "local.json").read_bytes())
        self.assertEqual(proof, archived["machine"])
        self.assertEqual(archived["revision"], self.revision)
        self.assertEqual(proof["covered"], 99)
        paths = proof["paths"]
        self.assertEqual(
            set(paths), {"depth", "zero", "overflow", "minimum", "ordinary"}
        )
        for name, result in paths.items():
            success = name in ("ordinary", "minimum")
            self.assertEqual(success, result["published"])
            self.assertEqual(success, 0x660 - 0x4E0 in result["offsets"])
            self.assertEqual(result["offsets"][-1], 0x560 - 0x4E0)

    def test_wrong_operation(self):
        graph = json.loads(self.graph)
        (node,) = [n for n in graph["nodes"] if n.get("id") == "lib.division"]
        node["body"]["tail"]["op"] = "%"
        changed = json.dumps(graph).encode()
        with self.assertRaisesRegex(ValueError, "unexpected checked graph"):
            v.selection(changed)
        # Re-pinning the digest alone must not select a different operation.
        with patch.object(v, "GRAPH", m.digest(changed)):
            with self.assertRaisesRegex(ValueError, "checked division selection"):
                v.selection(changed)

    def test_reject_link_drift(self):
        for raw in (
            self.raw[:-1],
            flip(self.raw, 4, 0),
            flip(self.raw, 33144 + 4 * 16 + 8, 2),
            flip(self.raw, 33448, 0),
            flip(self.raw, 33536, 0),
        ):
            with self.assertRaises(ValueError):
                m.extract(raw)
        with self.assertRaisesRegex(ValueError, "unreviewed entry"):
            m.prove(flip(self.raw, 0x690, 0))  # unreachable under the arena contract
        with self.assertRaisesRegex(ValueError, "unreviewed linked image"):
            m.prove(flip(self.raw, 0x854, 0))  # runtime outside the entry

    def test_arithmetic_words_before_digest(self):
        for at, case in [(0x57C, "overflow"), (0x580, "minimum"), (0x660, "ordinary")]:
            for bit in range(32):
                with self.subTest(offset=at, bit=bit), self.assertRaises(ValueError):
                    m.Division(m.extract(flip(self.raw, at, bit)), case).prove()

    def test_control_status_and_publication_before_digest(self):
        for at, bit, case in [
            (0x504, 0, "depth"),  # invert depth gate
            (0x54C, 0, "ordinary"),  # publish wrong register
            (0x55C, 10, "minimum"),  # corrupt stack restoration
            (0x56C, 24, "zero"),  # invert zero gate
            (0x570, 5, "overflow"),  # wrong minimum
            (0x578, 0, "ordinary"),  # invert minimum gate
            (0x5D8, 0, "zero"),  # redirect status call
            (0x600, 5, "overflow"),  # wrong record stride
            (0x650, 0, "ordinary"),  # corrupt restored depth
            (0xB3C, 0, "zero"),  # bzero stub
            (0xB90, 0, "overflow"),  # arithmetic code 5
            (0xBA0, 0, "zero"),  # arithmetic code 4
            (0xBB0, 0, "depth"),  # runtime code 1
            (0xC32, 0, "zero"),  # domain
            (0xCC7, 0, "overflow"),  # operation string
        ]:
            with self.subTest(offset=at), self.assertRaises(ValueError):
                m.Division(m.extract(flip(self.raw, at, bit)), case).prove()

    def test_replay_rejects_stale_bytes(self):
        with tempfile.TemporaryDirectory(dir=self.args.scratch) as root:
            path = Path(root) / "prior.json"
            args = [sys.executable, "-B", "-I", v.HERE / "validate.py"]
            for name, value in vars(self.args).items():
                args.extend(["--" + name, value if name != "verify" else path])
            # Generate a matching local receipt even if the helper was rebuilt.
            current = json.loads(v.study(self.args))
            current["cases"][0]["result"] = "ok|0"  # MIN / MIN is one
            path.write_text(
                json.dumps(current, sort_keys=True, separators=(",", ":")) + "\n"
            )
            code, out, err = v.check.run_command(args, Path(root), env={"TMPDIR": root})
            self.assertEqual(
                (code, out, err), (2, b"", b"division refused receipt mismatch\n")
            )


if __name__ == "__main__":
    unittest.main()
