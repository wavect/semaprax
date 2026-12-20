"""Refuse replay that identifies the wrong obligation even on the right program."""

import copy
import unittest

import body_replay
import regression


class Trace(unittest.TestCase):
    def setUp(self):
        self.node = dict(
            id="f",
            name="score",
            return_type_id="i64",
            params=[dict(type_id="i64")],
            requires_graph=[dict(id="pre")],
            ensures_graph=[dict(id="a"), dict(id="b")],
        )
        self.item = dict(phase="ensures", index=1, reason="postcondition")
        self.trace = dict(
            schema="semaprax.contract-trace.v1",
            source=regression.framed(b"semaprax.interpret.source.v1", b"fixture"),
            revision="r",
            function="root",
            outcome=regression.POST,
            dropped=0,
            events=[
                dict(function="f", clause=cid, phase=phase, outcome=result)
                for cid, phase, result in (
                    ("pre", "requires", "passed"),
                    ("a", "ensures", "passed"),
                    ("b", "ensures", "failed"),
                )
            ],
        )

    def check(self, trace):
        return body_replay.check_trace(
            trace, b"fixture", "r", "root", self.node, self.item, regression.POST
        )

    def test_exact_prefix_only(self):
        self.assertEqual(self.check(self.trace), "b")
        for key, bad in [
            ("function", "f"),
            ("revision", "other"),
            ("dropped", 1),
            ("dropped", False),
            ("source", "x"),
            ("schema", "x"),
            ("outcome", {}),
            ("events", self.trace["events"][1:]),
            ("events", self.trace["events"] * 2),
        ]:
            with self.subTest(key=key), self.assertRaises(ValueError):
                self.check(dict(self.trace, **{key: bad}))

    def test_same_phase_wrong_site_and_aborts(self):
        for key, bad in [
            ("function", "root"),
            ("phase", "requires"),
            ("clause", "a"),
            ("outcome", "aborted"),
        ]:
            trace = copy.deepcopy(self.trace)
            trace["events"][-1][key] = bad
            with self.subTest(key=key), self.assertRaises(ValueError):
                self.check(trace)
        self.item["index"] = 0
        with self.assertRaises(ValueError):
            self.check(self.trace)

    def test_private_caller_uses_only_typed_arguments(self):
        for args in [
            ["01"],
            ["-0"],
            ["true"],
            ["0); x()"],
            [str(2**63)],
            [],
            ["1", "2"],
            [True],
        ]:
            with self.subTest(args=args), self.assertRaises(ValueError):
                body_replay.caller(b"", self.node, args)
        self.node.update(params=[dict(type_id="bool")], return_type_id="bool")
        wrapper, identity = body_replay.caller(b"module m;", self.node, ["false"])
        self.assertIn(b"if score(false)", wrapper)
        self.assertIn(identity.encode(), wrapper)
