"""Validate launch arguments before starting the private diagnostics worker."""

from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).parent))
import server


class Launch(unittest.TestCase):
    def test_strict_options(self):
        args = ["--compiler", "/x", "--scratch=/a b"]
        self.assertEqual(
            server.options(["--prewarm", *args]), (Path("/x"), Path("/a b"), True)
        )
        for bad in (
            [],
            ["--compiler"],
            ["--scratch", "relative", "--compiler", "/x"],
            [*args, "--pre"],
            [*args, "--prewarm=0"],
            [*args, "--unknown"],
            [*args, "--scratch=/x"],
            [*args, "--prewarm", "--prewarm"],
        ):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                server.options(bad)

    def test_idle_prewarm_tears_down_on_eof(self):
        from io import BytesIO

        with (
            patch.object(server, "Worker") as worker,
            patch.object(server.sys, "stdin") as stream,
            patch.object(
                sys, "argv", ["server", "--compiler=/x", "--scratch=/y", "--prewarm"]
            ),
        ):
            stream.buffer = BytesIO()
            self.assertEqual(server.main(), 1)
            worker.return_value.start.assert_called_once()
            worker.return_value.abort.assert_called()
