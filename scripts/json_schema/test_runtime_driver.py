"""Hostile framing checks for the fixed runtime executable (ENGINE enables live tests)."""

import os
from pathlib import Path
import subprocess
import unittest

import native_wire

ENGINE = os.environ.get("ENGINE")


@unittest.skipUnless(ENGINE and Path(ENGINE).is_absolute(), "absolute ENGINE required")
class RuntimeDriver(unittest.TestCase):
    def run_engine(self, data):
        return subprocess.run([ENGINE], input=data, capture_output=True, timeout=30)

    def test_true_schema(self):
        docs = [b"0", b""]
        run = self.run_engine(b"\x00\x02\x00\x02" + native_wire.request(docs))
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual(native_wire.response(run.stdout, docs), [[0], [1, 0]])

    def test_rejects_bad_framing(self):
        wire = native_wire.request([b"0"])
        for data in (
            b"",
            b"\x00",
            b"\x00\x01\x00" + wire,
            b"\x00\x02\x00\x01" + wire,
            b"\x00\x02\x00\x03" + wire,
            b"\x00\x03\x00\x03\x00" + wire,
            b"\x00\x09\x00\x02" + wire,
            b"\x00\x02\x00\x02" + wire[:-1],
            b"\x00\x02\x00\x02" + wire + b"x",
        ):
            with self.subTest(data=data):
                self.assertNotEqual(self.run_engine(data).returncode, 0)

    def test_identity(self):
        result = subprocess.run([ENGINE, "--identity"], capture_output=True, timeout=30)
        self.assertEqual(result.returncode, 0)
        self.assertEqual(len(result.stdout.decode().split()), 5)


if __name__ == "__main__":
    unittest.main()
