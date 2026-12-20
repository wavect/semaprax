import io
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import buffer_preview as driver


def frame(a, b):
    return struct.pack(">4sII", b"SPX1", len(a), len(b)) + a + b


class Frames(unittest.TestCase):
    def test_exact_bytes(self):
        pair = [b"x\r\n", "α🙂\n".encode()]
        self.assertEqual(driver.read_pair(io.BytesIO(frame(*pair))), pair)

    def test_refusals(self):
        wire = frame(b"a", b"b")
        for bad in (
            b"",
            b"X" + wire[1:],
            wire[:-1],
            wire + wire,
            frame(b"", b"a"),
            frame(b"a", b"\xff"),
            struct.pack(">4sII", b"SPX1", 1 << 21, 1),
        ):
            with self.assertRaises(ValueError):
                driver.read_pair(io.BytesIO(bad))

    def test_mismatch_and_cleanup(self):
        with tempfile.TemporaryDirectory() as name:
            folder = Path(name).resolve()
            original = tempfile.tempdir
            with (
                patch.object(
                    driver.preview,
                    "generate",
                    return_value={"before": {"source": "wrong"}},
                ),
                self.assertRaisesRegex(ValueError, "snapshot"),
            ):
                driver.response(
                    Path(sys.executable), folder, "body", io.BytesIO(frame(b"a", b"b"))
                )
            self.assertEqual(list(folder.iterdir()), [])
            self.assertEqual(original, tempfile.tempdir)

    @unittest.skipUnless(os.environ.get("SPX"), "set SPX")
    def test_live(self):
        a = b'module test;\n@id("app.main") fn main() -> i64 ensures result == 0 { 0 }\n'
        b = a.replace(b"{ 0 }", b"{ 1 }")
        with tempfile.TemporaryDirectory() as name:
            folder = Path(name).resolve()
            for data, code in [
                (frame(a, b), 3),
                (frame(a, a), 0),
                (frame(a, b"invalid"), 2),
            ]:
                proc = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        driver.__file__,
                        "--compiler",
                        os.environ["SPX"],
                        "--scratch",
                        folder,
                        "--profile",
                        "body",
                    ],
                    capture_output=True,
                    input=data,
                    timeout=60,
                )
                self.assertEqual(proc.returncode, code, proc.stderr)
                if code == 2:
                    self.assertEqual(proc.stdout, b"")
                else:
                    doc = json.loads(proc.stdout)
                    self.assertEqual(doc["before"], driver.review.digest(a))
                    self.assertEqual(
                        doc["after"], driver.review.digest(b if code else a)
                    )
                    self.assertEqual(doc["preview"]["counts"]["lost"], int(code == 3))
                self.assertEqual(list(folder.iterdir()), [])
