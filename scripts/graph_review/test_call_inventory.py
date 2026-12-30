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


def bitwise_fixture(name="and", schema="semaprax.graph.v10"):
    def literal(value):
        return {
            "kind": "int",
            "id": f"literal-{value}",
            "type_id": "i64",
            "ownership_mode": "value",
            "value": str(value),
        }

    call = {
        "kind": "call",
        "id": "call-bitwise",
        "callee": f"core.num.i64_bit_{name}",
        "type_id": "i64",
        "ownership_mode": "value",
        "args": [literal(1), literal(2)],
    }
    return {
        "schema": schema,
        "view": {"kind": "module"},
        "nodes": [
            {
                "kind": "function",
                "id": "main",
                "identity_origin": "explicit",
                "persistent": True,
                "params": [],
                "return_type_id": "i64",
                "body": call,
                "requires_graph": [],
                "ensures_graph": [],
            }
        ],
    }


class InventoryTests(unittest.TestCase):
    def test_bitwise_unary_and_shift_inventory_arities(self):
        for name, arity in (
            ("i64_abs", 1),
            ("i64_min", 2),
            ("i64_max", 2),
            ("i64_bit_not", 1),
            ("i64_shl", 2),
            ("i64_shr", 2),
            ("i64_ushr", 2),
        ):
            graph = bitwise_fixture()
            call = graph["nodes"][0]["body"]
            call["callee"] = "core.num." + name
            call["args"] = call["args"][:arity]
            with self.subTest(name=name):
                with self.assertRaises(ValueError):
                    call_inventory.inventory(graph)
                call_inventory.inventory(graph, allow_bitwise=True)
                for args in (
                    [],
                    call["args"][:-1],
                    call["args"] + [copy.deepcopy(call["args"][0])],
                ):
                    changed = copy.deepcopy(graph)
                    changed["nodes"][0]["body"]["args"] = args
                    with self.assertRaises(ValueError):
                        call_inventory.inventory(changed, allow_bitwise=True)
                changed = copy.deepcopy(graph)
                changed["nodes"][0]["body"]["args"][0]["type_id"] = "bool"
                with self.assertRaises(ValueError):
                    call_inventory.inventory(changed, allow_bitwise=True)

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

    def test_bitwise_opt_in_is_exact_and_preserves_graph(self):
        for schema in ("semaprax.graph.v10", "semaprax.graph.v15"):
            for name in ("and", "or", "xor"):
                graph = bitwise_fixture(name, schema)
                original = copy.deepcopy(graph)
                with self.subTest(schema=schema, name=name):
                    with self.assertRaises(ValueError):
                        call_inventory.inventory(graph)
                    nodes, templates = call_inventory.inventory(
                        graph, allow_bitwise=True
                    )
                    self.assertEqual(graph, original)
                    self.assertEqual(templates, {})
                    self.assertEqual(
                        nodes["main"]["body"], original["nodes"][0]["body"]
                    )

    def test_bitwise_refuses_malformed_and_unknown_calls(self):
        mutations = (
            lambda c: c.update(callee="core.num.i64_bit_not"),
            lambda c: c.update(callee="other.i64_bit_and"),
            lambda c: c.update(args=[]),
            lambda c: c["args"].pop(),
            lambda c: c["args"].append(copy.deepcopy(c["args"][0])),
            lambda c: c.update(id=""),
            lambda c: c.pop("id"),
            lambda c: c.update(type_id="bool"),
            lambda c: c.update(ownership_mode="borrow"),
            lambda c: c["args"][0].update(type_id="bool"),
            lambda c: c["args"][1].update(ownership_mode="borrow"),
            lambda c: c["args"][0].update(
                kind="call", id="nested", callee="core.num.i64_bit_not", args=[]
            ),
        )
        for mutate in mutations:
            graph = bitwise_fixture()
            mutate(graph["nodes"][0]["body"])
            with self.subTest(mutate=mutate), self.assertRaises(ValueError):
                call_inventory.inventory(graph, allow_bitwise=True)

    def test_bitwise_refuses_colliding_nodes_and_other_profiles(self):
        for kind in ("function", "record", "function_template"):
            graph = bitwise_fixture()
            graph["nodes"].append(
                {
                    "id": "core.num.i64_bit_and",
                    "kind": kind,
                    "identity_origin": "explicit",
                    "persistent": True,
                }
            )
            with self.subTest(kind=kind), self.assertRaises(ValueError):
                call_inventory.inventory(graph, allow_bitwise=True)
        for schema in ("semaprax.graph.v14", "semaprax.graph.v34"):
            with self.subTest(schema=schema), self.assertRaises(ValueError):
                call_inventory.inventory(
                    bitwise_fixture(schema=schema), allow_bitwise=True
                )
        with self.assertRaises(ValueError):
            call_inventory.inventory(
                bitwise_fixture(), variants=True, allow_bitwise=True
            )
