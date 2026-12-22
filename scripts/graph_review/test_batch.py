"""Receipt replay and bounded decisions for alternatives to one baseline."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import batch as b

SPX = os.environ.get("SPX")
BASE = b'module demo;\n@id("app.main") fn main() -> i64 ensures result == 0 { 0 }\n'


class Encoding(unittest.TestCase):
    def test_exact_budget_and_all_decisions(self):
        doc = {"rows": [[i, "source", v, i] for i, v in enumerate((0, 4, 0))]}
        code, raw = b.render(doc, True)
        self.assertEqual(code, 4)
        self.assertEqual(json.loads(raw)["decisions"], [0, 4, 0])
        self.assertEqual(b.render(doc, True, len(raw)), (code, raw))
        with self.assertRaises(ValueError):
            b.render(doc, True, len(raw) - 1)
        self.assertNotEqual(b.render(dict(doc, baseline="new"), True)[1], raw)
        with self.assertRaises(ValueError):
            b.render(doc, True, prior=raw)

    def test_bad_inventory_or_packet_bound(self):
        for paths in ([], [Path("/missing")] * 17, [Path("relative")]):
            with self.assertRaises(ValueError):
                b.inputs(Path("/missing"), paths)
        with patch.object(b.ps, "BATCH_INPUT_LIMIT", 64), self.assertRaises(ValueError):
            b.packets(b"x", [b"y", b"z"])
        with self.assertRaises(ValueError):
            b.assemble({}, "a", BASE, [BASE], [])

    def test_endpoint_drift(self):
        with tempfile.TemporaryDirectory() as d:
            before = Path(d) / "before"
            before.write_bytes(BASE)
            with (
                patch.object(b.ps, "Session") as mock,
                patch.object(b, "assemble", return_value={"rows": [[0, "a", 0, 0]]}),
            ):
                session = mock.return_value
                session.source = BASE
                session.preview_batch.side_effect = lambda _: before.write_bytes(
                    BASE + b"\n"
                )
                with self.assertRaisesRegex(ValueError, "batch drift"):
                    b.run(None, before, [before], Path(d))


@unittest.skipUnless(SPX, "requires SPX")
class BatchLive(unittest.TestCase):
    def test_cli_and_cold(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            before, bad, receipt = [
                root / name for name in ("before.spx", "bad.spx", "receipt.json")
            ]
            before.write_bytes(BASE)
            bad.write_bytes(BASE.replace(b"{ 0 }", b"{ 1 }"))
            paths = [before, bad, bad]
            cmd = [
                sys.executable,
                "-I",
                "-B",
                b.__file__,
                "--compiler",
                SPX,
                "--before",
                before,
                "--scratch",
                root,
            ]
            for p in paths:
                cmd.extend(["--after", p])
            initial = subprocess.run(cmd, capture_output=True, timeout=100)
            self.assertEqual(initial.returncode, 3, initial.stderr)
            receipt.write_bytes(initial.stdout)
            doc = json.loads(initial.stdout)
            self.assertEqual([r[2:] for r in doc["rows"]], [[0, 0], [3, 1], [3, 1]])
            self.assertEqual(len(doc["reports"]), 2)

            def verify(seq):
                return b.run(Path(SPX), before, seq, root, receipt, True)

            with (
                patch.object(b.ps.Session, "preview_batch", side_effect=AssertionError),
                patch.object(b.preview, "generate", wraps=b.preview.generate) as fresh,
            ):
                code, wire = verify(paths)
            self.assertEqual(fresh.call_count, 3)
            self.assertEqual((code, json.loads(wire)["decisions"]), (3, [0, 3, 3]))
            self.assertEqual(json.loads(wire)["full"], b.review.digest(initial.stdout))
            with self.assertRaisesRegex(ValueError, "stale batch"):
                verify(paths[::-1])
            doc["rows"][2][2] = 0
            receipt.write_bytes(b.review.encode(doc))
            stale = subprocess.run(
                cmd + ["--verify", receipt], capture_output=True, timeout=100
            )
            self.assertEqual((stale.returncode, stale.stdout), (2, b""))
            self.assertIn(b"stale batch", stale.stderr)
            self.assertEqual(before.read_bytes(), BASE)


@unittest.skipUnless(
    os.environ.get("SPX_PREVIEW_WORKER"), "requires private preview worker"
)
class ResidentCLI(unittest.TestCase):
    def test_decisions_and_independent_replay(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d).resolve()
            before, bad, receipt = [
                root / name for name in ("before.spx", "bad.spx", "full.json")
            ]
            before.write_bytes(BASE)
            bad.write_bytes(BASE.replace(b"{ 0 }", b"{ 1 }"))

            def invoke(*args, code=3):
                result = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        b.__file__,
                        "--compiler",
                        os.environ["SPX_PREVIEW_WORKER"],
                        "--before",
                        before,
                        "--scratch",
                        root,
                        "--after",
                        before,
                        "--after",
                        bad,
                        *args,
                    ],
                    capture_output=True,
                    timeout=90,
                )
                self.assertEqual(result.returncode, code, result.stderr)
                return result.stdout

            data = invoke("--resident")
            receipt.write_bytes(data)
            self.assertEqual(invoke("--verify", receipt), data)
            compact = json.loads(invoke("--compact", "--resident"))
            self.assertEqual(compact["decisions"], [0, 3])
            self.assertEqual(compact["full"], b.review.digest(data))
            for flags in [
                ("--graph-batch",),
                ("--verify", receipt),
                ("--max-bytes", "1"),
            ]:
                self.assertEqual(invoke("--resident", *flags, code=2), b"")
            self.assertEqual(before.read_bytes(), BASE)
