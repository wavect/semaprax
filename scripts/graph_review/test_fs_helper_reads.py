"""Read and mixed-operation helper provenance regressions."""

import copy
import unittest
from unittest.mock import patch

import fs_flow
from test_fs_flow import expr, fixture, inspect


def mixed_fixture():
    graph, selection = fixture()
    root = graph["nodes"][0]
    body = root["body"]
    body.update(type_id="bool", ownership_mode="value")
    helper = dict(
        kind="function",
        id="mixed",
        params=[],
        return_type_id="bool",
        effects=["fs.read", "fs.write"],
        requires_graph=[],
        ensures_graph=[],
        calls=[],
        body=body,
    )

    def call(name):
        return expr(
            "call",
            name,
            callee="mixed",
            args=[],
            type_id="bool",
            ownership_mode="value",
        )

    root["body"] = expr(
        "block",
        "outer",
        statements=[dict(kind="let", binding=dict(id="x"), value=call("first"))],
        tail=call("second"),
    )
    root["calls"] = ["mixed"]
    root["effects"] = ["fs.read", "fs.write"]
    graph["nodes"].append(helper)
    for fact in graph["filesystem"]["calls"]:
        fact["function"] = "mixed"
    return graph, selection


class HelperReads(unittest.TestCase):
    def test_transitive_effect_and_shared_inner_call(self):
        graph, selection = mixed_fixture()
        root = graph["nodes"][0]
        wrapper = copy.deepcopy(graph["nodes"][1])
        wrapper.update(
            id="wrapper", calls=["mixed"], body=dict(root["body"]["tail"], id="inside")
        )
        graph["nodes"].append(wrapper)
        root["calls"] = ["wrapper"]
        root["body"]["tail"]["callee"] = "wrapper"
        root["body"]["statements"][0]["value"]["callee"] = "wrapper"
        rows = inspect(graph, selection)["findings"]
        self.assertEqual(
            [r["source_calls"] for r in rows],
            [["first", "inside"], ["second", "inside"]],
        )
        wrapper["effects"] = ["fs.write"]
        with self.assertRaisesRegex(ValueError, "effect mismatch"):
            inspect(graph, selection)

    def test_distinct_parents_and_duplicate_invocation_refusal(self):
        graph, selection = mixed_fixture()
        graph["nodes"][0]["body"]["tail"]["id"] = "first"
        with self.assertRaisesRegex(ValueError, "duplicate call"):
            inspect(graph, selection)

    def test_bound_path_materialization_and_finding_size(self):
        graph, selection = mixed_fixture()
        with patch.object(fs_flow, "MAX_PATH_STEPS", 1):
            with self.assertRaisesRegex(ValueError, "path limit"):
                inspect(graph, selection)
        with patch.object(fs_flow.review, "MAX_REPORT", 1):
            with self.assertRaisesRegex(ValueError, "finding size"):
                inspect(graph, selection)

    def test_local_read_write_invocation_provenance(self):
        graph, selection = mixed_fixture()
        rows = inspect(graph, selection)["findings"]
        self.assertEqual(
            [(r["source_calls"], r["sink_calls"]) for r in rows],
            [(["first"], ["first"]), (["second"], ["second"])],
        )

    def test_missing_effect_or_wrong_owner_refuses(self):
        graph, selection = mixed_fixture()
        for mutate in (
            lambda g: g["nodes"][0].update(effects=["fs.write"]),
            lambda g: g["nodes"][1].update(effects=["fs.write"]),
            lambda g: g["filesystem"]["calls"][0].update(function="run"),
        ):
            bad = copy.deepcopy(graph)
            mutate(bad)
            with self.assertRaises(ValueError):
                inspect(bad, selection)
