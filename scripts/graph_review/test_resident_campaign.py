"""Cross-mode receipts must not depend on transport or bypass refusals."""

import importlib.util
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

HAS_Z3 = importlib.util.find_spec("z3") is not None
if HAS_Z3:
    import resident_campaign as resident

COMPILER = os.environ.get("SPX_PREVIEW_WORKER")


@unittest.skipUnless(HAS_Z3 and COMPILER, "requires z3 and SPX_PREVIEW_WORKER")
class Resident(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.compiler = Path(COMPILER)
        self.src = self.root / "source.spx"
        self.src.write_bytes(b'module probe;\n@id("app.main") fn main() -> i64 { 0 }\n')

    def test_exact_cold_replay(self):
        result, calls = resident.generate(self.compiler, self.src, self.root)
        self.assertEqual(
            calls, dict(worker_graph=1, worker_interpret=1, worker_trace=0)
        )
        self.assertIsNone(resident.review._preview_worker.get())
        cold = resident.campaign.generate(self.compiler, self.src, self.root)
        self.assertEqual(cold, result)
        receipt = self.root / "full.json"
        receipt.write_bytes(resident.review.encode(cold))
        args = [
            sys.executable,
            "-I",
            "-B",
            resident.__file__,
            "--compiler",
            self.compiler,
            "--scratch",
            self.root,
            "--source",
            self.src,
            "--verify",
            receipt,
            "--compact",
        ]
        proc = subprocess.run(args, capture_output=True, timeout=60)
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertEqual(
            proc.stdout,
            resident.campaign.render(cold, True, resident.review.MAX_REPORT),
        )
        receipt.write_bytes(receipt.read_bytes() + b" ")
        proc = subprocess.run(args, capture_output=True, timeout=60)
        self.assertEqual((proc.returncode, proc.stdout), (2, b""))

    def test_refusals_restore_context(self):
        with patch.object(resident.preview_worker, "MAX_REQUESTS", 1):
            with self.assertRaisesRegex(ValueError, "worker input limit"):
                resident.generate(self.compiler, self.src, self.root)
        self.assertIsNone(resident.review._preview_worker.get())
        binary = resident.regression.file_digest(self.compiler)
        with patch.object(
            resident.regression, "file_digest", side_effect=[binary, "drift"]
        ):
            with self.assertRaisesRegex(ValueError, "worker startup drift"):
                resident.generate(self.compiler, self.src, self.root)
        self.assertIsNone(resident.review._preview_worker.get())
        with patch.object(
            resident.campaign,
            "generate",
            return_value={
                "compiler": resident.regression.file_digest(self.compiler),
                "rows": [],
            },
        ):
            with self.assertRaisesRegex(ValueError, "worker mismatch"):
                resident.generate(self.compiler, self.src, self.root)
        self.assertIsNone(resident.review._preview_worker.get())
        self.assertEqual(list(self.root.iterdir()), [self.src])
