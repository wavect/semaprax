import copy
import unittest

import call_inventory


def fixture():
    primitive = {"kind": "primitive", "name": "i64"}
    parameter = {"kind": "type_parameter", "owner": "f", "index": 0}
    instance = "semaprax.function-instance.v1:1:f:1:3:i64"
    execution = f"semaprax.function-execution.v1:generic:{len(instance)}:{instance}"
    template = {
        "kind": "function_template",
        "id": "f",
        "persistent": True,
        "identity_origin": "explicit",
        "effects": [],
        "type_parameters": [{"id": "parameter:1:f:0", "owner": "f", "index": 0}],
        "params": [{"type": parameter, "ownership_mode": "value"}],
        "return_type": parameter,
    }
    concrete = {
        "kind": "function_instance",
        "id": execution,
        "persistent": False,
        "template": "f",
        "instance": instance,
        "type_arguments": [primitive],
        "params": [{"id": "p", "type": primitive, "ownership_mode": "value"}],
        "result_id": "r",
        "return_type": primitive,
        "body": {"kind": "place", "id": "e", "type_id": "i64"},
        "requires_graph": [],
        "ensures_graph": [],
    }
    call = {
        "kind": "call_instance",
        "instance": instance,
        "template": "f",
        "type_arguments": [primitive],
        "type_id": "i64",
        "args": [{"kind": "int", "type_id": "i64"}],
    }
    ordinary = {
        "kind": "function",
        "id": "main",
        "identity_origin": "explicit",
        "persistent": True,
        "params": [],
        "return_type_id": "i64",
        "body": call,
    }
    return {
        "schema": "semaprax.graph.v34",
        "view": {"kind": "module"},
        "nodes": [template, concrete, ordinary],
    }, execution


class InventoryTests(unittest.TestCase):
    def test_instance_and_no_mutation(self):
        graph, execution = fixture()
        original = copy.deepcopy(graph)
        nodes, templates = call_inventory.inventory(graph)
        self.assertEqual(graph, original)
        self.assertEqual(templates, {"f": [execution]})
        self.assertEqual(nodes["main"]["body"]["callee"], execution)
        self.assertEqual(nodes[execution]["body"]["id"], "e")
        self.assertEqual(nodes[execution]["result"]["type_id"], "i64")

    def test_empty_template_and_ordinary(self):
        graph, _ = fixture()
        graph["nodes"] = graph["nodes"][:1]
        self.assertEqual(call_inventory.inventory(graph), ({}, {"f": []}))
        graph = {
            "schema": "semaprax.graph.v10",
            "view": {"kind": "module"},
            "nodes": [
                {
                    "id": "f",
                    "kind": "function",
                    "identity_origin": "explicit",
                    "persistent": True,
                }
            ],
        }
        self.assertIn("f", call_inventory.inventory(graph)[0])

    def test_hostile(self):
        for mutate in (
            lambda g: g.update(view={"kind": "other"}),
            lambda g: g["nodes"].append(copy.deepcopy(g["nodes"][0])),
            lambda g: g["nodes"][0].update(identity_origin="generated"),
            lambda g: g["nodes"][1].update(id="wrong"),
            lambda g: g["nodes"][1].update(template="missing"),
            lambda g: g["nodes"][1]["type_arguments"][0].update(name="u8"),
            lambda g: g["nodes"][1].update(params=[]),
            lambda g: g["nodes"][1].update(
                return_type={"kind": "primitive", "name": "bool"}
            ),
            lambda g: g["nodes"][2]["body"].update(template="other"),
            lambda g: g["nodes"][2]["body"].update(instance="missing"),
            lambda g: g["nodes"][2]["body"].update(args=[]),
        ):
            graph, _ = fixture()
            mutate(graph)
            with self.subTest(mutate=mutate), self.assertRaises(ValueError):
                call_inventory.inventory(graph)
