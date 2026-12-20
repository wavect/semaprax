"""Refuse invalid arithmetic claims even when both verification exits match."""

from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import overflow_trial as trial


class OverflowControls(unittest.TestCase):
    def test_adjacent_values_and_guard(self):
        self.assertEqual(trial.LAST_SAFE + 10, (1 << 63) - 1)
        self.assertEqual(trial.FIRST_UNSAFE + 10, 1 << 63)
        for guarded in (True, False):
            vera, spx = trial.fixtures(guarded)
            for source in (vera, spx):
                self.assertEqual(str(trial.LAST_SAFE).encode() in source, guarded)
                self.assertIn(b"+ 10", source)
                self.assertIn(str(trial.MAX).encode(), source)

    def test_wrong_trap_kind_and_return(self):
        trap = dict(
            ok=False,
            file="probe.vera",
            diagnostics=[dict(error_code="E800", trap_kind="overflow")],
        )
        self.assertEqual(
            trial.vera_outcome(trap, 1, False, trial.FIRST_UNSAFE)["trap_kind"],
            "overflow",
        )
        for code, guarded, value in (
            (0, False, trial.FIRST_UNSAFE),
            (1, True, trial.FIRST_UNSAFE),
            (1, False, trial.LAST_SAFE),
        ):
            with self.assertRaises(ValueError):
                trial.vera_outcome(trap, code, guarded, value)
        returned = dict(
            ok=True, file="probe.vera", function="bar", value=trial.MAX - 1, stdout=""
        )
        with self.assertRaises(ValueError):
            trial.vera_outcome(returned, 0, False, trial.LAST_SAFE)

    def test_typed_status_and_input(self):
        exact = trial.expected_spx(False, trial.FIRST_UNSAFE)
        trial.check_outcome(exact, False, trial.FIRST_UNSAFE)
        with self.assertRaises(ValueError):
            trial.check_outcome(exact, True, trial.FIRST_UNSAFE)
        exact["status"]["code"] = True
        with self.assertRaises(ValueError):
            trial.check_outcome(exact, False, trial.FIRST_UNSAFE)
        for value in (str(trial.LAST_SAFE), str(trial.MAX + 1), f"+{trial.MAX}", True):
            with self.assertRaises(ValueError):
                trial.unsafe_argument(value)

    def test_receipt_must_be_exact(self):
        self.assertEqual(
            trial.render({"outcome": "returned"}, None), b'{"outcome":"returned"}\n'
        )
        with self.assertRaisesRegex(ValueError, "stale"):
            trial.render({"outcome": "returned"}, b'{"outcome":"failed"}\n')

    def test_strict_verifier_model(self):
        original = f"Postcondition does not hold in function 'bar'.\n  Counterexample:\n      @Int.0 = {trial.FIRST_UNSAFE}\n      @Int.result = {trial.MAX + 1}"
        self.assertEqual(trial.read_model(original)["input"], str(trial.FIRST_UNSAFE))
        for text in (
            original.replace(str(trial.MAX + 1), str(trial.MAX)),
            original.replace(str(trial.FIRST_UNSAFE), str(trial.LAST_SAFE)),
            original + "0",
            None,
        ):
            with self.assertRaises(ValueError):
                trial.read_model(text)
