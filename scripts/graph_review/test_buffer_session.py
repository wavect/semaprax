"""Exercise the streaming binary channel separately from one-shot stdin."""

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
from test_buffer_preview import frame


def edit(version, data):
    return struct.pack(">4sII", b"SPX2", version, len(data)) + data


class WorkerTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.out = io.BytesIO()
        mock = patch.object(driver.preview_session, "Session")
        self.instance = mock.start()
        self.addCleanup(mock.stop)
        self.engine = self.instance.return_value
        self.engine.preview.return_value = (0, b'{"profile":"body","status":"clear"}')

    def serve(self, data):
        try:
            driver.serve(
                Path(sys.executable), self.root, "body", io.BytesIO(data), self.out
            )
        finally:
            self.assertEqual(list(self.root.iterdir()), [])

    def test_candidate_only_frames_and_eof(self):
        self.serve(frame(b"base", b"first") + edit(2, "β".encode()) + edit(3, b"base"))
        rows = [json.loads(line) for line in self.out.getvalue().splitlines()]
        self.assertEqual([x["version"] for x in rows], [1, 2, 3])
        self.assertEqual(self.instance.call_count, 1)
        self.assertEqual(self.engine.preview.call_count, 3)
        for row, expected in zip(rows, [b"first", "β".encode(), b"base"], strict=True):
            self.assertEqual(row["result"]["before"], driver.review.digest(b"base"))
            self.assertEqual(row["result"]["after"], driver.review.digest(expected))

    def test_malformed_second_never_gets_a_reply(self):
        for bad in (
            edit(1, b"a"),
            edit(3, b"a"),
            edit(2, b""),
            edit(2, b"\xff"),
            edit(2, b"abc")[:-1],
            b"SPX",
            frame(b"a", b"b"),
            struct.pack(">4sII", b"SPX2", 2, driver.review.MAX_SOURCE + 1),
        ):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                self.out = io.BytesIO()
                self.serve(frame(b"base", b"first") + bad)
            self.assertEqual(len(self.out.getvalue().splitlines()), 1)

    def test_driver_and_baseline_drift(self):
        with (
            patch.object(driver.regression, "file_digest", side_effect=["a", "a", "b"]),
            self.assertRaises(ValueError),
        ):
            self.serve(frame(b"a", b"b"))

        def drift(*args, **kwargs):
            self.instance.call_args.args[1].write_bytes(b"drift")
            return 0, b'{"profile":"body","status":"clear"}'

        self.engine.preview.side_effect = drift
        with self.assertRaises(ValueError):
            self.serve(frame(b"a", b"b"))
        self.assertEqual(self.out.getvalue(), b"")

    def test_budget_and_cap(self):
        with patch.object(driver, "LIMIT", 20), self.assertRaises(ValueError):
            self.serve(frame(b"a", b"b"))
        self.assertEqual(self.out.getvalue(), b"")
        with patch.object(driver.preview_session, "MAX_REQUESTS", 2):
            self.serve(frame(b"a", b"b") + edit(2, b"c") + edit(3, b"d"))
        self.assertEqual(len(self.out.getvalue().splitlines()), 2)


@unittest.skipUnless(os.getenv("SPX"), "set SPX")
class LiveWorker(unittest.TestCase):
    def test_accepted_then_invalid_candidate(self):
        a = b'module test;\n@id("app.main") fn main() -> i64 ensures result == 0 { 0 }\n'
        with tempfile.TemporaryDirectory() as name:
            folder = Path(name).resolve()
            run = subprocess.run(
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
                    "--session",
                ],
                input=frame(a, a) + edit(2, b"not a module") + edit(3, a),
                capture_output=True,
                timeout=60,
            )
            self.assertEqual(run.returncode, 2)
            result = json.loads(run.stdout)
            self.assertEqual((result["version"], result["exit"]), (1, 0))
            self.assertNotIn(b"not a module", run.stderr)
            self.assertEqual(list(folder.iterdir()), [])
