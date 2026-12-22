"""Actual multi-edit transport through cold generation and exact replay."""

import json
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import edit_packet
import multi_edit
import preview_session
import preview_wire
import review
from test_prove_live import SPX, Z3

HERE = Path(__file__).resolve().parent
TRIAL = HERE.parents[1] / "benchmarks/cross-language-v1/vera/incremental_trial.py"


@unittest.skipUnless(SPX and Z3, "set SPX and install z3-solver")
class Replay(unittest.TestCase):
    def invoke(self, *args, code=0):
        proc = subprocess.run(
            [sys.executable, "-I", "-B", edit_packet.__file__, *args],
            capture_output=True,
            timeout=90,
        )
        self.assertEqual(proc.returncode, code, proc.stderr)
        if code:
            self.assertFalse(proc.stdout)
        return proc.stdout

    def test_anchored_cold_replay_and_mixed_session(self):
        old = runpy.run_path(str(TRIAL))["sources"]("semaprax")["unchanged"]
        head, sep, tail = old.rpartition(b"    x\n")
        self.assertTrue(sep)
        new = "// π\n".encode() + head + b"    x + 0\n" + tail
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            before, after, packet, receipt = [
                root / n for n in ("before.spx", "after.spx", "packet", "prior")
            ]
            before.write_bytes(old)
            after.write_bytes(new)
            wire = self.invoke(
                "pack", "--before", before, "--after", after, "--anchored"
            )
            self.assertEqual(json.loads(wire)[0], multi_edit.ANCHORED)
            self.assertEqual(multi_edit.restore(old, wire), new)
            packet.write_bytes(wire)
            args = [
                "preview",
                "--compiler",
                SPX,
                "--scratch",
                root,
                "--profile",
                "body",
                "--before",
                before,
                "--packet",
                packet,
            ]
            cold = self.invoke(*args)
            receipt.write_bytes(cold)
            self.assertEqual(
                self.invoke(
                    *args, "--verify", receipt, "--expect-full", review.digest(cold)
                ),
                cold,
            )
            session = preview_session.Session(
                Path(SPX), before, "body", root, incremental=True
            )
            self.assertEqual(session.preview(wire, 1), (0, cold))
            self.assertEqual(session.preview(wire, 2, prior=cold), (0, cold))
            single = edit_packet.pack(old, new)
            stale = multi_edit.pack(old + b"!", new, anchored=True)
            with patch.object(
                preview_session.batch_graphs,
                "CompiledGraphs",
                side_effect=AssertionError,
            ):
                for bad in (stale, wire + b" ", b"[]"):
                    with self.assertRaises(ValueError):
                        session.preview_batch([(single, 3), (bad, 4)], graph_batch=True)
                    self.assertEqual(session.version, 2)
            self.assertEqual(
                session.preview_batch([(single, 3), (wire, 4)], graph_batch=True),
                [(0, cold)] * 2,
            )
            with self.assertRaisesRegex(ValueError, "stale version"):
                session.preview(wire, 4)
            with (
                patch.object(multi_edit, "__file__", str(before)),
                self.assertRaisesRegex(ValueError, "tool drift"),
            ):
                session.preview(wire, 5)
            self.assertEqual((before.read_bytes(), after.read_bytes()), (old, new))

    def test_explicit_local_receipt(self):
        old = runpy.run_path(str(TRIAL))["sources"]("semaprax")["unchanged"]
        first = old.replace(b"    x\n", b"    x + 0\n", 1)
        head, sep, tail = first.rpartition(b"    x\n")
        self.assertTrue(sep)
        new = head + b"    x + 0\n" + tail
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            before, after, packet, receipt = [
                root / n for n in ("before.spx", "after.spx", "packet", "prior")
            ]
            before.write_bytes(old)
            after.write_bytes(new)
            data = self.invoke("pack", "--before", before, "--after", after, "--multi")
            self.assertEqual(json.loads(data)[0], multi_edit.SCHEMA)
            self.assertEqual(multi_edit.restore(old, data), new)
            packet.write_bytes(data)
            args = [
                "preview",
                "--compiler",
                SPX,
                "--scratch",
                root,
                "--profile",
                "body",
                "--before",
                before,
                "--packet",
                packet,
            ]
            raw = self.invoke(*args)
            self.assertEqual(json.loads(raw)["status"], "clear")
            receipt.write_bytes(raw)
            ref = ["--expect-full", review.digest(raw)]
            self.invoke(*args, *ref, code=2)
            args.extend(["--verify", receipt])
            compact = self.invoke(*args, *ref, "--compact")
            packed = self.invoke(*args, *ref, "--packed")
            self.assertEqual(preview_wire.unpack(packed), compact)
            self.assertEqual(json.loads(compact)["full"], ref[1])
            self.invoke(*args, *ref, "--packed", "--max-bytes", "1", code=2)
            receipt.write_bytes(raw + b" ")
            self.invoke(*args, *ref, code=2)
            self.invoke(
                *args, "--expect-full", review.digest(receipt.read_bytes()), code=2
            )
            self.assertEqual((before.read_bytes(), after.read_bytes()), (old, new))


if __name__ == "__main__":
    unittest.main()
