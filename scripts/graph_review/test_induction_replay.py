import unittest
from unittest.mock import patch

import induction_replay as replay
from test_call_eval import binary, boolean, expr, function, integer


def recursive():
    p = dict(id="x", name="x", type_id="i64", ownership_mode="value")
    x = expr("place", "i64", place=dict(root="x", projections=[]))
    again = expr(
        "call",
        "i64",
        id="recursive-site",
        callee="f",
        args=[binary("-", x, integer(1))],
    )
    body = expr(
        "if",
        "i64",
        condition=binary("==", x, integer(0), "bool"),
        then=integer(0),
        **{"else": again},
    )
    node = function(body, post=[boolean(False, "post")])
    node.update(id="f", name="f", params=[p])
    return {"f": node}


class InductionReplayTests(unittest.TestCase):
    def test_bitwise_opt_in_preserves_recursive_frames_and_limits(self):
        nodes = recursive()
        nodes["f"]["body"]["then"] = expr(
            "call",
            "i64",
            id="word-site",
            callee="core.num.i64_bit_xor",
            args=[integer(-1), integer(1)],
        )
        with self.assertRaises((KeyError, ValueError)):
            replay.concrete(nodes, "f", ["2"])
        found = replay.concrete(nodes, "f", ["2"], allow_bitwise=True)
        self.assertEqual(found["failure"]["stack"], ["f", "f", "f"])
        self.assertEqual(
            found["failure"]["sites"], ["recursive-site", "recursive-site"]
        )
        self.assertEqual(found["failure"]["phase"], "ensures")
        with patch.object(replay, "MAX_STEPS", 1):
            self.assertIsNone(replay.concrete(nodes, "f", ["2"], allow_bitwise=True))
        with patch.object(replay, "MAX_EVENTS", 0):
            self.assertIsNone(replay.concrete(nodes, "f", ["2"], allow_bitwise=True))
        with self.assertRaises(ValueError):
            replay.replay(
                None, b"", {}, nodes, "f", ["2"], variants=True, allow_bitwise=True
            )

    def test_recursive_failure_preserves_frames_and_sites(self):
        found = replay.concrete(recursive(), "f", ["2"])
        self.assertEqual(found["failure"]["stack"], ["f", "f", "f"])
        self.assertEqual(
            found["failure"]["sites"], ["recursive-site", "recursive-site"]
        )
        self.assertEqual(found["failure"]["phase"], "ensures")
        self.assertEqual(found["events"][-1]["outcome"], "failed")

    def test_depth_and_steps_return_none_without_interpreter(self):
        info = dict(schema="semaprax.graph.v10")
        with patch.object(
            replay.regression,
            "evaluate",
            side_effect=AssertionError("interpreter called"),
        ):
            self.assertIsNone(replay.replay(None, b"", info, recursive(), "f", ["100"]))
            with patch.object(replay, "MAX_STEPS", 1):
                self.assertIsNone(
                    replay.replay(None, b"", info, recursive(), "f", ["2"])
                )

    def test_return_and_event_capacity(self):
        nodes = recursive()
        nodes["f"]["ensures_graph"] = []
        self.assertIsNone(replay.concrete(nodes, "f", ["2"]))
        nodes = recursive()
        with patch.object(replay, "MAX_EVENTS", 0):
            self.assertIsNone(replay.concrete(nodes, "f", ["2"]))

    def test_root_false_precondition_rejected_but_nested_is_retained(self):
        nodes = recursive()
        nodes["f"]["requires_graph"] = [boolean(False, "pre")]
        with self.assertRaises(ValueError):
            replay.replay(
                None, b"", dict(schema="semaprax.graph.v10"), nodes, "f", ["1"]
            )
        with self.assertRaises(ValueError):
            replay.concrete(nodes, "f", ["01"])
