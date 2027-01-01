"""Byte drift remains observable even when the file metadata agrees."""

import hashlib
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import compiler_reads
import review


class CompilerIdentity(unittest.TestCase):
    def test_solver_snapshot_detects_same_size_drift_and_eof(self):
        with tempfile.TemporaryDirectory() as work:
            exe, lib = Path(work) / "compiler", Path(work) / "solver"
            exe.write_bytes(b"compiler")
            original = b"s" * compiler_reads.BLOCK + b"olver"
            lib.write_bytes(original)
            stat = lib.stat()
            with compiler_reads.checking(exe, batch=True):
                reads = review._tool_reads.get()
                reads.select_library(lib)
                self.assertEqual(review._file_digest(lib), review.digest(original))
                for changed in (b"!" + original[1:], original[:-1] + b"!", original[:-1], original + b"!"):
                    lib.write_bytes(changed)
                    os.utime(lib, ns=(stat.st_atime_ns, stat.st_mtime_ns))
                    with self.assertRaisesRegex(ValueError, "solver library .* drift"):
                        review._file_digest(lib)
                lib.write_bytes(original)
                self.assertEqual(review._file_digest(lib), review.digest(original))
                with self.assertRaisesRegex(ValueError, "solver library path drift"):
                    reads.select_library(exe)
            with patch.object(compiler_reads, "LIBRARY_LIMIT", len(original) - 1):
                with compiler_reads.checking(exe, batch=True):
                    reads = review._tool_reads.get()
                    reads.select_library(lib)
                    self.assertEqual(review._file_digest(lib), review.digest(original))
                    self.assertIsNone(reads.library_blocks)
                    changed = original[:-1] + b"!"
                    lib.write_bytes(changed)
                    self.assertEqual(review._file_digest(lib), review.digest(changed))

    def test_first_live_read_and_private_backing(self):
        with tempfile.TemporaryDirectory() as work:
            exe = Path(work) / "compiler"
            original = b"abc" * compiler_reads.BLOCK + b"last"
            for scratch in (None, Path(work)):
                exe.write_bytes(original)
                with compiler_reads.checking(exe, scratch=scratch):
                    reader = review._tool_reads.get()
                    reader.join()
                    if scratch:
                        self.assertEqual(reader.blocks, [])
                        self.assertEqual(reader.backing.tell(), len(original))
                    # An earlier background read cannot authorize execution.
                    exe.write_bytes(original[:-1] + b"!")
                    with self.assertRaisesRegex(ValueError, "compiler byte drift"):
                        review._file_digest(exe)
                if scratch:
                    self.assertTrue(reader.backing.closed)
                self.assertEqual(list(Path(work).iterdir()), [exe])
                self.assertIsNone(review._tool_reads.get())

    @unittest.skipUnless(sys.platform == "darwin", "Mac launcher stages a copy")
    def test_private_stage_matches_live_bytes_before_use(self):
        with tempfile.TemporaryDirectory() as work:
            exe = Path(work) / "compiler"
            staged = Path(work) / "compiler.snapshot"
            exe.write_bytes(b"test")
            for data in (b"test", b"best", b"tes"):
                staged.write_bytes(data)
                if data == b"test":
                    with compiler_reads.checking(exe, scratch=Path(work)):
                        self.assertFalse(staged.exists())
                        self.assertEqual(review._file_digest(exe), review.digest(data))
                else:
                    with self.assertRaisesRegex(ValueError, "drift"):
                        with compiler_reads.checking(exe, scratch=Path(work)):
                            review._file_digest(exe)
                self.assertEqual(list(Path(work).iterdir()), [exe])

    def test_failed_background_read_is_fatal(self):
        with tempfile.TemporaryDirectory() as work:
            exe = Path(work) / "compiler"
            exe.write_bytes(b"test")
            with patch.object(Path, "open", side_effect=OSError("read failed")):
                with self.assertRaisesRegex(OSError, "read failed"):
                    with compiler_reads.checking(exe, scratch=Path(work)):
                        pass
            self.assertIsNone(review._tool_reads.get())
            self.assertEqual(list(Path(work).iterdir()), [exe])

    def test_inventory_joins_before_return_and_rejects_replaced_bytes(self):
        import compiler_verify
        import threading

        with tempfile.TemporaryDirectory() as work:
            exe = Path(work) / "compiler"
            original = b"abc" * (1 << 20) + b"tail"
            exe.write_bytes(original)
            if sys.platform == "darwin":
                (Path(work) / "compiler.snapshot").write_bytes(original)
            with compiler_reads.checking(exe, scratch=Path(work)):
                expected = review.digest(original)
                with patch.object(compiler_verify, "tools", return_value={"a": 1}):
                    self.assertEqual(
                        compiler_verify.checked_identities(exe), ({"a": 1}, expected)
                    )
                    exe.write_bytes(original[:-1] + b"!")
                    with self.assertRaisesRegex(ValueError, "compiler byte drift"):
                        compiler_verify.checked_identities(exe)
                with patch.object(
                    compiler_verify, "tools", side_effect=ValueError("tool failure")
                ):
                    with self.assertRaisesRegex(ValueError, "tool failure"):
                        compiler_verify.checked_identities(exe)
                self.assertFalse(
                    any(t.name == "live-compiler" for t in threading.enumerate())
                )

    def test_exact_bytes_and_scope(self):
        with tempfile.TemporaryDirectory() as work:
            exe = Path(work) / "compiler"
            original = b"a" * compiler_reads.BLOCK + b"tail"
            expected = "sha256:" + hashlib.sha256(original).hexdigest()
            for altered in (
                original[:-1],
                original + b"!",
                original[:-1] + b"!",
                b"z" + original[1:],
            ):
                exe.write_bytes(original)
                with self.assertRaisesRegex(ValueError, "compiler (byte|length) drift"):
                    with compiler_reads.checking(exe):
                        self.assertEqual(review._file_digest(exe), expected)
                        self.assertEqual(review._file_digest(exe), expected)
                        exe.write_bytes(altered)
                        review._file_digest(exe)
                self.assertIsNone(review._tool_reads.get())
                self.assertNotEqual(review._file_digest(exe), expected)
            with patch.object(compiler_reads, "LIMIT", 1), compiler_reads.checking(exe):
                self.assertNotEqual(review._file_digest(exe), expected)
                exe.write_bytes(original)
                self.assertEqual(review._file_digest(exe), expected)


if __name__ == "__main__":
    unittest.main()
