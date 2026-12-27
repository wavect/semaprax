"""Reject history drift even if the final candidate bytes still agree."""

import importlib.util
from pathlib import Path
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("cost", Path(__file__).with_name("resident_cost.py"))
cost = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cost)


class Costs(unittest.TestCase):
    def test_exact_history_and_frame_drift(self):
        states, frames = cost.feedback.history("semaprax")
        cost.authenticate(states, frames)
        for changed in [frames[:-1], [frames[0], frames[2], frames[1], *frames[3:]],
                        [*frames[:-1], frames[-1] + b"\n"]]:
            with self.assertRaises(ValueError):
                cost.authenticate(states, changed)
        with self.assertRaisesRegex(ValueError, "state drift"):
            cost.authenticate([states[0], states[0], *states[2:]], frames)

    def test_different_intermediate_with_same_last_buffer_is_not_a_match(self):
        states = [b"a", b"b", b"c"]
        plan = cost.sender.session(states[0], states[1:])
        _, frames = cost.r.prepare(states[0], plan)
        other = cost.sender.session(states[0], [b"z", states[-1]])
        with patch.object(cost.sender, "session", return_value=other):
            with self.assertRaisesRegex(ValueError, "candidate replay"):
                cost.plans(states, frames)
