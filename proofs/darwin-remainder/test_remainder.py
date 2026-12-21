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
import replay as v  # noqa: E402

m = v.entry


def flip(raw, at, bit):
    buf = bytearray(raw)
    buf[at + bit // 8] ^= 1 << (bit % 8)
    return bytes(buf)


class Signed(unittest.TestCase):
    def test_exact_boundaries(self):
        for a, b, expected in [(0, 0, 6), (v.LO, 0, 6), (v.LO, -1, 7)]:
            self.assertEqual(v.oracle(a, b)[0]["status"]["code"], expected)
        for a, b, n in [
            (v.LO, 1, 0),
            (v.LO, v.LO, 0),
            (v.LO + 1, -1, 0),
            (v.HI, v.LO, v.HI),
            (v.HI, 3, 1),
            (v.LO, 3, -2),
            (7, 3, 1),
            (-7, 3, -1),
            (7, -3, 1),
            (-7, -3, -1),
        ]:
            self.assertEqual(v.oracle(a, b)[1], f"ok|{n}\n".encode())
        for a in (True, v.HI + 1, v.LO - 1):
            with self.assertRaises(ValueError):
                v.oracle(a, 0)

    def test_archive(self):
        d = json.loads((v.HERE / "local.json").read_bytes())
        self.assertEqual(d["files"]["remainder.spx"], v.SOURCE)
        self.assertEqual(d["files"]["graph.json"], v.GRAPH)
        self.assertEqual(d["files"]["generated.c"], v.GENERATED)
        self.assertEqual(d["files"]["driver.c"], v.DRIVER)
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
        self.assertEqual(proof["covered"], 100)
        paths = proof["paths"]
        self.assertEqual(
            set(paths), {"depth", "zero", "overflow", "minimum", "ordinary"}
        )
        for name, result in paths.items():
            success = name in ("ordinary", "minimum")
            self.assertEqual(success, result["published"])
            self.assertEqual(success, 0x660 - 0x4E0 in result["offsets"])
            self.assertEqual(success, 0x664 - 0x4E0 in result["offsets"])
            self.assertEqual(result["offsets"][-1], 0x560 - 0x4E0)

    def test_wrong_operation(self):
        graph = json.loads(self.graph)
        (node,) = [n for n in graph["nodes"] if n.get("id") == "lib.remainder"]
        node["body"]["tail"]["op"] = "/"
        changed = json.dumps(graph).encode()
        with self.assertRaisesRegex(ValueError, "unexpected checked graph"):
            v.selection(changed)
        # Re-pinning the digest alone must not select a different operation.
        with patch.object(v, "GRAPH", m.digest(changed)):
            with self.assertRaisesRegex(ValueError, "checked remainder selection"):
                v.selection(changed)

    def test_reject_swapped_codes(self):
        graph = json.loads(self.graph)
        (node,) = [n for n in graph["nodes"] if n.get("id") == "lib.remainder"]
        (source,) = node["cleanup"]["status_sources"]
        zero, overflow = source["producer"]["normalized_cases"]
        zero["code"], overflow["code"] = overflow["code"], zero["code"]
        changed = json.dumps(graph).encode()
        with patch.object(v, "GRAPH", m.digest(changed)):
            with self.assertRaisesRegex(ValueError, "checked remainder selection"):
                v.selection(changed)

    def test_c_drift_before_compilation(self):
        invoke = v.command

        def changed(work, program, *args):
            self.assertEqual(program, self.args.helper)
            result = invoke(work, program, *args)
            path = work / "generated.c"
            body = path.read_bytes()
            self.assertIn(b"*result_out = a % b;", body)
            path.write_bytes(
                body.replace(b"*result_out = a % b;", b"*result_out = a / b;")
            )
            return result

        with tempfile.TemporaryDirectory(dir=self.args.scratch) as root:
            with (
                patch.object(v, "command", side_effect=changed),
                self.assertRaisesRegex(ValueError, "unreviewed generated C"),
            ):
                v.build(self.args, Path(root))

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
            m.prove(flip(self.raw, 0x858, 0))  # runtime outside the entry

    def test_arithmetic_words_before_digest(self):
        for at, case in [
            (0x57C, "overflow"),
            (0x580, "minimum"),
            (0x660, "ordinary"),
            (0x664, "minimum"),
        ]:
            for bit in range(32):
                with self.subTest(offset=at, bit=bit):
                    self.check_mutation(at, bit, case)

    def check_mutation(self, offset, bit, case):
        img = m.extract(flip(self.raw, offset, bit))
        with self.assertRaises(ValueError) as refusal:
            m.Remainder(img, case).prove()
        self.assertNotIn("timeout", str(refusal.exception))
        self.assertNotIn("unknown", str(refusal.exception))

    def test_control_status_and_publication_before_digest(self):
        for at, bit, case in [
            (0x504, 0, "depth"),  # invert depth gate
            (0x548, 24, "depth"),  # publish on depth failure
            (0x54C, 0, "ordinary"),  # publish wrong register
            (0x55C, 10, "minimum"),  # corrupt stack restoration
            (0x56C, 24, "zero"),  # invert zero gate
            (0x570, 5, "overflow"),  # wrong minimum
            (0x578, 0, "ordinary"),  # invert minimum gate
            (0x5D8, 0, "zero"),  # redirect status call
            (0x600, 5, "overflow"),  # wrong record stride
            (0x650, 0, "ordinary"),  # corrupt restored depth
            (0x654, 24, "overflow"),  # publish on arithmetic failure
            (0xB40, 0, "zero"),  # bzero stub
            (0xBA0, 0, "overflow"),  # arithmetic code 7
            (0xBB0, 0, "zero"),  # arithmetic code 6
            (0xBB4, 0, "zero"),  # status class
            (0xBA8, 0, "overflow"),  # retryability
            (0xBC0, 0, "depth"),  # runtime code 1
            (0xC42, 0, "zero"),  # domain
            (0xCD7, 0, "overflow"),  # operation string
        ]:
            with self.subTest(offset=at):
                self.check_mutation(at, bit, case)

    def test_replay_rejects_stale_bytes(self):
        with tempfile.TemporaryDirectory(dir=self.args.scratch) as root:
            path = Path(root) / "prior.json"
            args = [sys.executable, "-B", "-I", v.HERE / "replay.py"]
            for name, value in vars(self.args).items():
                args.extend(["--" + name, value if name != "verify" else path])
            # Generate a matching local receipt even if the helper was rebuilt.
            current = json.loads(v.study(self.args))
            current["cases"][0]["result"] = "ok|1"  # MIN % MIN is zero
            path.write_text(
                json.dumps(current, sort_keys=True, separators=(",", ":")) + "\n"
            )
            code, out, err = v.check.run_command(args, Path(root), env={"TMPDIR": root})
            self.assertEqual(
                (code, out, err), (2, b"", b"remainder refused receipt mismatch\n")
            )


if __name__ == "__main__":
    unittest.main()
