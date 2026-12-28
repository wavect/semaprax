"""Offline timeout controls at the three comparison driver entry points."""
import contextlib
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest import mock

import bend_boolean_driver as boolean
import law16_checked_u32_nonadmission as historical
import run as laws


class DriverDeadlines(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(mock.patch("subprocess.Popen", side_effect=AssertionError("spawn")))
        self.commands = ["--commands", str(Path(__file__).with_name("commands.example.json"))]
        self.bend = ["--bend-root", str(self.root), "--bun", "bun"]
        self.pinned = ["--semaprax", __file__, "--raw-artifact-dir", str(self.root / "raw")]

    def test_invalid_times_stop_before_discovery_or_output(self):
        output = self.root / "new" / "report.json"
        for driver, args, first in [
            (laws, self.commands, "load"),
            (boolean, self.bend, "git_head"),
            (historical, self.pinned, "reference"),
        ]:
            for value in ["NaN", "inf", "-inf", "1e9999", "0", "-0.0", "-0.5", "1e-9999"]:
                with self.subTest(driver=driver.__name__, value=value):
                    errors = io.StringIO()
                    with mock.patch.object(driver, first, side_effect=AssertionError("discovery")):
                        with contextlib.redirect_stderr(errors), self.assertRaises(SystemExit) as exit:
                            driver.main([*args, "--output", str(output), f"--timeout-seconds={value}"])
                    self.assertEqual(exit.exception.code, 2)
                    self.assertIn("timeout must be finite and positive", errors.getvalue())
                    self.assertEqual(list(self.root.iterdir()), [])

    def test_positive_fraction_and_defaults_reach_the_original_boundaries(self):
        (self.root / "bend2").mkdir()
        (self.root / "bend2/main.ts").touch()
        for index, extra in enumerate([[], ["--timeout-seconds", "0.125"]]):
            timeout = 0.125 if extra else 120
            output = self.root / f"laws-{index}.json"
            with mock.patch.object(laws, "identities", return_value={"bend": {"status": "ok"}}), \
                 mock.patch.object(laws, "execute", return_value=[]) as execute:
                laws.main([*self.commands, "--output", str(output), *extra])
            self.assertEqual(execute.call_args.args[-1], timeout)
            self.assertEqual(json.loads(output.read_text())["configuration"]["timeout_seconds"], timeout)

            output = self.root / f"boolean-{index}.json"
            with mock.patch.object(boolean, "git_head", return_value=boolean.PINNED_BEND_COMMIT), \
                 mock.patch.object(boolean, "invoke", return_value={"status": "unavailable"}) as invoke:
                boolean.main([*self.bend, "--output", str(output), *extra])
            self.assertEqual([call.args[-1] for call in invoke.call_args_list], [timeout] * 2)

            output = self.root / f"historical-{index}.json"
            raw = self.root / f"raw-{index}"
            with mock.patch.object(historical, "reference", return_value={"sha256": historical.PINNED_SEMAPRAX_SHA256}), \
                 mock.patch.object(historical, "invoke", return_value={}) as invoke, \
                 mock.patch.object(historical, "expected_parser_nonadmission", return_value=False):
                historical.main([*self.pinned[:-1], str(raw), "--output", str(output), *extra])
            self.assertEqual([call.args[-1] for call in invoke.call_args_list], [0.125 if extra else 15] * 2)


if __name__ == "__main__":
    unittest.main()
