"""Byte drift remains observable even when the file metadata agrees."""

import hashlib
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import compiler_reads
import review


class CompilerIdentity(unittest.TestCase):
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
