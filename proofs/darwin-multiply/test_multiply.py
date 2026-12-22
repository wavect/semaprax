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
        for a, b in [
            (v.LO, -1),
            (v.LO, v.LO),
            (v.HI, 2),
            (3037000500, 3037000500),
            (v.LO, 2),
        ]:
            self.assertEqual(v.oracle(a, b)[0]["status"]["code"], 3)
        for a, b, n in [
            (v.LO, 1, v.LO),
            (v.LO, 0, 0),
            (v.LO + 1, -1, v.HI),
            (v.HI, 1, v.HI),
            (3037000499, 3037000499, 9223372030926249001),
            (-7, 3, -21),
            (-7, -3, 21),
        ]:
            self.assertEqual(v.oracle(a, b)[1], f"ok|{n}\n".encode())
        for a in (True, v.HI + 1, v.LO - 1):
            with self.assertRaises(ValueError):
                v.oracle(a, 0)

    def test_select_paths_for_concrete_signed_products(self):
        # Instantiate the symbolic wide word independently of the native code.
        # An unsigned high-half rule would reject negative in-range products.
        z = m.z
        product, depth, paths = m.arms()
        for a, b in v.CASES:
            hi = z.SignExt(64, m.bv(a)) * z.SignExt(64, m.bv(b))
            concrete = z.simplify(hi)
            self.assertEqual(concrete.as_signed_long(), a * b)
            for d in (255, 256):
                active = [
                    name
                    for name, condition in paths.items()
                    if z.is_true(
                        z.simplify(
                            z.substitute(
                                condition, (product, concrete), (depth, m.bv(d, 32))
                            )
                        )
                    )
                ]
                expected = (
                    "depth"
                    if d == 256
                    else "success"
                    if v.LO <= a * b <= v.HI
                    else "overflow"
                )
                self.assertEqual(active, [expected])

    def test_archive(self):
        d = json.loads((v.HERE / "local.json").read_bytes())
        self.assertEqual(d["files"]["multiply.spx"], v.SOURCE)
        self.assertEqual(d["files"]["graph.json"], v.GRAPH)
        self.assertEqual(d["files"]["generated.c"], v.GENERATED)
        self.assertEqual(d["files"]["driver.c"], v.DRIVER)
        self.assertEqual(d["files"]["probe"], m.IMAGE)
        self.assertEqual(d["machine"]["body"], m.BODY)
        self.assertEqual(len(d["cases"]), 169)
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
        self.assertEqual(proof["covered"], 85)
        paths = proof["paths"]
        self.assertEqual(set(paths), {"depth", "overflow", "success"})
        for name, result in paths.items():
            self.assertEqual(name == "success", result["published"])
            for offset in (0x568, 0x56C, 0x570, 0x574):
                self.assertEqual(name != "depth", offset - 0x4E0 in result["offsets"])
            self.assertEqual(result["offsets"][-1], 0x55C - 0x4E0)

    def test_wrong_operation(self):
        graph = json.loads(self.graph)
        (node,) = [n for n in graph["nodes"] if n.get("id") == "lib.multiply"]
        node["body"]["tail"]["op"] = "/"
        changed = json.dumps(graph).encode()
        with self.assertRaisesRegex(ValueError, "unexpected checked graph"):
            v.selection(changed)
        # Re-pinning the digest alone must not select a different operation.
        with patch.object(v, "GRAPH", m.digest(changed)):
            with self.assertRaisesRegex(ValueError, "checked multiply selection"):
                v.selection(changed)

    def test_reject_wrong_code(self):
        graph = json.loads(self.graph)
        (node,) = [n for n in graph["nodes"] if n.get("id") == "lib.multiply"]
        (source,) = node["cleanup"]["status_sources"]
        (overflow,) = source["producer"]["normalized_cases"]
        overflow["code"] = 2
        changed = json.dumps(graph).encode()
        with patch.object(v, "GRAPH", m.digest(changed)):
            with self.assertRaisesRegex(ValueError, "checked multiply selection"):
                v.selection(changed)

    def test_c_drift_before_compilation(self):
        invoke = v.command

        def changed(work, program, *args):
            self.assertEqual(program, self.args.helper)
            result = invoke(work, program, *args)
            path = work / "generated.c"
            body = path.read_bytes()
            self.assertIn(b"__builtin_mul_overflow(a, b, &result)", body)
            path.write_bytes(
                body.replace(
                    b"__builtin_mul_overflow(a, b, &result)",
                    b"__builtin_sub_overflow(a, b, &result)",
                )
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
            m.prove(flip(self.raw, 0x640, 0))  # unreachable under the arena contract
        with self.assertRaisesRegex(ValueError, "unreviewed linked image"):
            m.prove(flip(self.raw, 0x81C, 0))  # runtime outside the entry

    def test_arithmetic_words_before_digest(self):
        for at, case in [
            (0x568, "success"),
            (0x56C, "overflow"),
            (0x570, "success"),
            (0x574, "overflow"),
        ]:
            for bit in range(32):
                with self.subTest(offset=at, bit=bit):
                    self.check_mutation(at, bit, case)

    def check_mutation(self, offset, bit, case):
        img = m.extract(flip(self.raw, offset, bit))
        with self.assertRaises(ValueError) as refusal:
            m.Multiply(img, case).prove()
        self.assertNotIn("timeout", str(refusal.exception))
        self.assertNotIn("unknown", str(refusal.exception))

    def test_control_status_and_publication_before_digest(self):
        for at, bit, case in [
            (0x500, 0, "depth"),  # invert depth gate
            (0x540, 24, "depth"),  # publish on depth failure
            (0x544, 0, "success"),  # publish wrong register
            (0x558, 10, "success"),  # corrupt stack restoration
            (0x5A8, 0, "overflow"),  # redirect status call
            (0x5D4, 5, "overflow"),  # wrong record stride
            (0x628, 0, "success"),  # store wrong depth
            (0x62C, 24, "overflow"),  # publish on arithmetic failure
            (0xB04, 0, "overflow"),  # bzero stub
            (0xB60, 0, "overflow"),  # arithmetic code 3
            (0xB64, 0, "overflow"),  # status class
            (0xB68, 0, "overflow"),  # retryability
            (0xB70, 0, "depth"),  # runtime code 1
            (0xBF2, 0, "overflow"),  # domain
            (0xC87, 0, "overflow"),  # operation string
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
            current["cases"][0]["result"] = "ok|1"  # MIN * MIN overflows
            path.write_text(
                json.dumps(current, sort_keys=True, separators=(",", ":")) + "\n"
            )
            code, out, err = v.check.run_command(args, Path(root), env={"TMPDIR": root})
            self.assertEqual(
                (code, out, err), (2, b"", b"multiply refused receipt mismatch\n")
            )


if __name__ == "__main__":
    unittest.main()
