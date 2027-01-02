"""Byte drift remains observable even when the file metadata agrees."""

import hashlib
import io
import os
from pathlib import Path
import sys
import tempfile
from types import SimpleNamespace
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

    def test_private_library_backing_detects_drift_and_closes(self):
        with tempfile.TemporaryDirectory() as work:
            scratch = Path(work) / "scratch"
            scratch.mkdir()
            exe, lib = Path(work) / "compiler", Path(work) / "solver"
            exe.write_bytes(b"compiler")
            # Cover a partial final block and an exact block boundary.
            for original in (
                b"s" * compiler_reads.BLOCK + b"olver",
                b"s" * (2 * compiler_reads.BLOCK),
            ):
                lib.write_bytes(original)
                stat = lib.stat()
                with compiler_reads.checking(exe, scratch=scratch, batch=True):
                    reads = review._tool_reads.get()
                    reads.select_library(lib)
                    self.assertEqual(review._file_digest(lib), review.digest(original))
                    self.assertIsNone(reads.library_blocks)
                    backing = reads.library_backing
                    for changed in (
                        b"!" + original[1:],
                        original[:-1] + b"!",
                        original[:-1],
                        original[: compiler_reads.BLOCK],
                        b"",
                        original + b"!",
                    ):
                        lib.write_bytes(changed)
                        os.utime(lib, ns=(stat.st_atime_ns, stat.st_mtime_ns))
                        with self.assertRaisesRegex(
                            ValueError, "solver library (byte|length) drift"
                        ):
                            review._file_digest(lib)
                    # A new inode with the same size and times is still read.
                    replacement = Path(work) / "replacement"
                    replacement.write_bytes(original[:-1] + b"!")
                    os.utime(replacement, ns=(stat.st_atime_ns, stat.st_mtime_ns))
                    replacement.replace(lib)
                    with self.assertRaisesRegex(ValueError, "solver library byte drift"):
                        review._file_digest(lib)
                    lib.write_bytes(original)
                    self.assertEqual(review._file_digest(lib), review.digest(original))
                    self.assertIs(reads.library_backing, backing)
                    if os.name == "posix":
                        self.assertEqual(list(scratch.iterdir()), [])
                self.assertTrue(backing.closed)
                self.assertEqual(list(scratch.iterdir()), [])

    def test_private_library_scope_and_limit(self):
        with tempfile.TemporaryDirectory() as work:
            exe, lib = Path(work) / "compiler", Path(work) / "solver"
            exe.write_bytes(b"compiler")
            lib.write_bytes(b"solver")
            with patch.object(compiler_reads, "LIBRARY_LIMIT", 5):
                with compiler_reads.checking(exe, scratch=Path(work), batch=True):
                    reads = review._tool_reads.get()
                    reads.select_library(lib)
                    for data in (b"solver", b"solveR"):
                        lib.write_bytes(data)
                        self.assertEqual(review._file_digest(lib), review.digest(data))
                    self.assertIsNone(reads.library_backing)
            # Cancellation leaves through the same scope as any other failure.
            with self.assertRaises(KeyboardInterrupt):
                with compiler_reads.checking(exe, scratch=Path(work), batch=True):
                    reads = review._tool_reads.get()
                    reads.select_library(lib)
                    review._file_digest(lib)
                    raise KeyboardInterrupt
            self.assertTrue(reads.library_backing.closed)
            self.assertTrue(reads.backing.closed)
            self.assertIsNone(review._tool_reads.get())
            self.assertEqual(sorted(Path(work).iterdir()), [exe, lib])

    def test_interrupted_library_snapshot_is_never_published(self):
        class Backing(io.BytesIO):
            def write(self, chunk):
                if isinstance(self.failure, BaseException):
                    raise self.failure
                return super().write(chunk) - self.failure

        original = b"s" * compiler_reads.BLOCK + b"olver"
        with tempfile.TemporaryDirectory() as work:
            exe, lib = Path(work) / "compiler", Path(work) / "solver"
            exe.write_bytes(b"compiler")
            lib.write_bytes(original)
            with compiler_reads.checking(exe, scratch=Path(work), batch=True):
                reads = review._tool_reads.get()
                reads.join()
                reads.select_library(lib)
                for failure, error, message in (
                    (OSError("disk full"), OSError, "disk full"),
                    (KeyboardInterrupt("stop"), KeyboardInterrupt, "stop"),
                    (1, ValueError, "short snapshot write"),
                ):
                    backing = Backing()
                    backing.failure = failure
                    with patch.object(
                        compiler_reads.tempfile, "TemporaryFile", return_value=backing
                    ):
                        with self.assertRaisesRegex(error, message):
                            review._file_digest(lib)
                    self.assertTrue(backing.closed)
                    self.assertIsNone(reads.library_backing)
                # The library shrinks or grows after its size was observed.
                for size, message in (
                    (len(original) + 1, "short solver library read"),
                    (len(original) - 1, "solver library length drift"),
                ):
                    with patch.object(
                        compiler_reads.os,
                        "fstat",
                        return_value=SimpleNamespace(st_size=size),
                    ):
                        with lib.open("rb") as stream:
                            # Create the handle outside the patched fstat.
                            backing = io.BytesIO()
                            with patch.object(
                                compiler_reads.tempfile,
                                "TemporaryFile",
                                return_value=backing,
                            ):
                                with self.assertRaisesRegex(ValueError, message):
                                    reads.digest(lib, stream)
                    self.assertTrue(backing.closed)
                    self.assertIsNone(reads.library_backing)
                # Nothing partial survives. A later check reads from scratch.
                self.assertEqual(review._file_digest(lib), review.digest(original))
            self.assertEqual(sorted(Path(work).iterdir()), [exe, lib])

    def test_comparison_rejects_short_reads_and_backing_drift(self):
        class Short(io.BytesIO):
            # Fill the whole buffer but report one byte fewer on a late read.
            # Equal buffer contents must not hide the short count.
            reads = 0

            def readinto(self, buffer):
                self.reads += 1
                return super().readinto(buffer) - (self.reads == 2)

        block = compiler_reads.BLOCK
        original = b"s" * (2 * block)
        size = len(original)
        for name in ("compiler", "solver library"):
            for live, saved, message in (
                (Short(original), io.BytesIO(original), f"{name} byte drift"),
                (io.BytesIO(original), Short(original), "short snapshot read"),
                # Either file can end on a block boundary after a match.
                (
                    io.BytesIO(original[:block]),
                    io.BytesIO(original),
                    f"{name} byte drift",
                ),
                (
                    io.BytesIO(original),
                    io.BytesIO(original[:block]),
                    "short snapshot read",
                ),
                (
                    io.BytesIO(original),
                    io.BytesIO(original + b"!"),
                    "snapshot length drift",
                ),
                (
                    io.BytesIO(original + b"!"),
                    io.BytesIO(original),
                    f"{name} length drift",
                ),
                (
                    io.BytesIO(original),
                    io.BytesIO(original[:-1] + b"!"),
                    f"{name} byte drift",
                ),
            ):
                with self.subTest(name=name, message=message):
                    with self.assertRaisesRegex(ValueError, f"^{message}$"):
                        compiler_reads.compare(live, saved, size, name)
            # Start from byte zero wherever the previous check stopped.
            saved = io.BytesIO(original)
            saved.seek(7)
            compiler_reads.compare(io.BytesIO(original), saved, size, name)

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
