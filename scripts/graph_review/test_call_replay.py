import copy
import unittest
from unittest.mock import patch

import call_replay
import regression
from test_call_eval import binary, boolean, call, function, integer


class ReplayTests(unittest.TestCase):
    def setUp(self):
        self.nodes = {
            "root": function(
                integer(1),
                post=[binary("==", call("inner"), integer(0), "bool", id="outer")],
            ),
            "inner": function(integer(0), [boolean(False, "inner")]),
        }
        self.item = dict(
            args=[], phase="ensures", index=0, clause="outer", status="refuted"
        )
        self.info = dict(schema="semaprax.graph.v34", revision="r", compiler="c")

    def test_graph_only_nested(self):
        result = call_replay.checked_graph_only(
            self.info, self.nodes, "root", self.item
        )
        self.assertEqual(result["mode"], "checked_graph_only")
        self.assertEqual(result["failure"]["stack"], ["root", "inner"])
        for update in (
            dict(index=1),
            dict(clause="wrong"),
            dict(phase="body", clause=None),
            dict(status="proved"),
        ):
            with self.subTest(update=update), self.assertRaises(ValueError):
                call_replay.checked_graph_only(
                    self.info, self.nodes, "root", dict(self.item, **update)
                )

    def test_false_root_precondition_rejected(self):
        nodes = {"root": function(integer(0), [boolean(False, "p")])}
        with self.assertRaises(ValueError):
            call_replay.checked_graph_only(
                self.info, nodes, "root", dict(self.item, phase="domain", clause=None)
            )

    def test_trace_exact(self):
        expected = dict(
            events=[dict(function="f", clause="c", phase="ensures", outcome="failed")],
            outcome=regression.POST,
        )
        trace = dict(
            schema="semaprax.contract-trace.v1",
            source=regression.framed(b"semaprax.interpret.source.v1", b"s"),
            revision="r",
            function="wrapper",
            dropped=0,
            **expected,
        )
        call_replay.check_trace(trace, b"s", "r", "wrapper", expected)
        for key, value in [
            ("dropped", False),
            ("events", []),
            ("revision", "bad"),
            ("function", "f"),
            ("outcome", {}),
        ]:
            changed = copy.deepcopy(trace)
            changed[key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                call_replay.check_trace(changed, b"s", "r", "wrapper", expected)

    def test_generic_wrapper_uses_concrete_arguments(self):
        generic = function(integer(0), post=[boolean(False, "inner")])
        generic.update(
            name="keep",
            template="lib.keep",
            type_arguments=[{"kind": "primitive", "name": "i64"}],
        )
        nodes = {"instance": generic}
        item = dict(args=[], phase="ensures", index=0, clause="inner", status="refuted")
        wrapper_node = {"body": {"kind": "call", "callee": "instance"}}
        graph = {"revision": "wrapped", "nodes": []}
        expected = call_replay.call_eval.evaluate(nodes, "instance", [])
        trace = dict(
            schema="semaprax.contract-trace.v1",
            source=regression.framed(
                b"semaprax.interpret.source.v1", b"source\nkeep<i64>()"
            ),
            revision="wrapped",
            function="wrapper",
            dropped=0,
            events=[dict(expected["events"][0], function="lib.keep")],
            outcome=expected["outcome"],
        )
        import json

        with (
            patch.object(
                call_replay.body_replay,
                "caller",
                return_value=(b"source\nkeep()", "wrapper"),
            ),
            patch.object(
                call_replay.review,
                "compile_snapshot",
                return_value=(json.dumps(graph).encode(), "c"),
            ) as compile_snapshot,
            patch.object(
                call_replay.call_inventory,
                "inventory",
                return_value=({"instance": generic, "wrapper": wrapper_node}, {}),
            ),
            patch.object(
                call_replay.regression,
                "run",
                return_value=(1, json.dumps(trace).encode()),
            ),
        ):
            result = call_replay.replay(
                None, b"source", self.info, nodes, "instance", item
            )
        self.assertEqual(result["mode"], "interpreter_wrapper")
        self.assertEqual(result["clause"], "inner")
        self.assertEqual(compile_snapshot.call_args.args[1], b"source\nkeep<i64>()")
