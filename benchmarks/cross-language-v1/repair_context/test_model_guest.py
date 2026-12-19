import hashlib
from pathlib import Path
from types import SimpleNamespace
import tempfile
import unittest
from unittest.mock import patch

from model_guest import Refusal, count, replay


class ModelGuest(unittest.TestCase):
    def test_count(self):
        self.assertEqual(count(b"123 steps\n"), 123)
        self.assertEqual(count(b"x86-run: 42 steps\n"), 42)
        for bad in (b"", b"0 steps\n", b"2 steps", b"2 steps\nmore\n", b"02 steps\n"):
            with self.subTest(bad=bad), self.assertRaises(Refusal):
                count(bad)

    def test_hash_refused_before_launch_or_write(self):
        with tempfile.TemporaryDirectory() as root, patch("model_guest.subprocess.run") as call:
            with self.assertRaisesRegex(Refusal, "image_drift"):
                replay(Path("/missing"), b"guest", "sha256:" + "0" * 64, b"1\n", Path(root))
            call.assert_not_called()
            self.assertEqual(list(Path(root).iterdir()), [])

    def test_runs_and_status(self):
        with tempfile.TemporaryDirectory() as root:
            root = Path(root)
            runner = root / "runner"
            runner.write_bytes(b"not executed")
            runner.chmod(0o700)
            image = b"guest"
            digest = "sha256:" + hashlib.sha256(image).hexdigest()
            seen = []

            def fake(argv, **kwargs):
                seen.append(argv)
                kwargs["stdout"].write(b"1\n")
                kwargs["stderr"].write(b"123 steps\n")
                return SimpleNamespace(returncode=0)

            with patch("model_guest.subprocess.run", fake):
                result = replay(runner, image, digest, b"1\n", root)
            self.assertEqual([x["seed"] for x in result["runs"]], [1, 17])
            self.assertEqual([x["steps"] for x in result["runs"]], [123, 123])
            self.assertEqual([x[-2:] for x in seen], [["1", "./program"], ["17", "./program"]])
            with patch("model_guest.subprocess.run", return_value=SimpleNamespace(returncode=1)):
                with self.assertRaisesRegex(Refusal, "runner_status"):
                    replay(runner, image, digest, b"1\n", root)


if __name__ == "__main__":
    unittest.main()
