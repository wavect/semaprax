"""Offline checks for the one-test hosted replay guard."""

from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import opt_linker_test as replay  # noqa: E402

SUCCESS = (
    f"running 1 test\ntest {replay.TEST} ... ok\n\n"
    "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 211 filtered out; finished in 0.1s\n"
)


class LinkerGuard(unittest.TestCase):
    def test_exact_summary(self):
        replay.check_output(SUCCESS)
        for text in (
            SUCCESS.replace(replay.TEST, "a_different_test"),
            SUCCESS.replace("1 passed", "0 passed"),
            SUCCESS.replace("0 ignored", "1 ignored"),
            SUCCESS.replace("0 failed", "1 failed"),
            SUCCESS.replace(" ... ok", " ... ignored"),
            SUCCESS + SUCCESS,
            "",
        ):
            with self.assertRaises(RuntimeError):
                replay.check_output(text)

    def test_linux_stalls(self):
        with (
            patch.object(replay.Path, "is_file", return_value=True),
            patch.object(
                replay.Path,
                "read_text",
                side_effect=["some avg10=0.00", "some avg10=1.00"],
            ),
        ):
            self.assertFalse(replay.pressure())
            self.assertTrue(replay.pressure())

    def test_initial_pressure(self):
        with (
            patch.object(replay, "memory", return_value=(1000, 0)),
            patch.object(replay.subprocess, "Popen") as launch,
        ):
            with self.assertRaisesRegex(RuntimeError, "insufficient"):
                replay.main()
            launch.assert_not_called()

    def test_stop_on_pressure_or_swap_growth(self):
        for bad in ((1024, 0), (4096 * 1024, replay.MAX_SWAP_GROWTH_KIB + 1)):
            with (
                patch.object(
                    replay, "memory", side_effect=[(4096 * 1024, 0), bad, bad]
                ),
                patch.object(replay.subprocess, "Popen") as launch,
                patch.object(replay.os, "killpg") as kill,
                patch.object(replay, "pressure", return_value=False),
            ):
                proc = launch.return_value
                proc.poll.return_value = None
                with self.assertRaisesRegex(RuntimeError, "pressure stop"):
                    replay.main()
                kill.assert_called_once_with(proc.pid, replay.signal.SIGTERM)
                self.assertIn("--exact", launch.call_args.args[0])
                self.assertIn(replay.TEST, launch.call_args.args[0])


if __name__ == "__main__":
    unittest.main()
