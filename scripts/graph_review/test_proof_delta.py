import copy
import unittest

import proof_delta


def clause(value, identity):
    return {
        "id": identity,
        "kind": "binary",
        "op": "==",
        "left": {"kind": "place", "place": {"root": "x", "projections": []}},
        "right": {"kind": "int", "value": str(value)},
    }


def fixture(profile="body"):
    kind = "function_template" if profile == "templates" else "function"
    node = {
        "id": "f",
        "kind": kind,
        "persistent": True,
        "params": [{"id": "x"}],
        "result_id": "r",
        "body": {"kind": "int", "value": "0"},
        "requires_graph": [],
        "ensures_graph": [clause(1, "old")],
    }
    graph = {"nodes": [node]}
    obligations = [
        {
            "phase": "ensures",
            "index": 0,
            "status": "proved",
            "reason": "holds",
            "args": None,
        }
    ]
    if profile != "templates":
        obligations = [
            {
                "phase": "domain",
                "index": 0,
                "status": "proved",
                "reason": "satisfiable",
                "args": ["0"],
            },
            {
                "phase": "body",
                "index": 0,
                "status": "proved",
                "reason": "safe",
                "args": None,
            },
        ] + obligations
    schema, field = proof_delta.SCHEMAS[profile]
    report = {
        "schema": schema,
        field: [{"id": "f", "status": "proved", "obligations": obligations}],
    }
    return report, graph


class ProofDeltaTests(unittest.TestCase):
    def test_loss_and_recovery_with_replay(self):
        for profile in proof_delta.SCHEMAS:
            old, graph = fixture(profile)
            new = copy.deepcopy(old)
            row = new[proof_delta.SCHEMAS[profile][1]][0]["obligations"][-1]
            row.update(
                status="refuted",
                reason="postcondition",
                args=["1"],
                replay={"status": "confirmed"},
            )
            delta = proof_delta.compare(profile, old, graph, new, graph)
            self.assertEqual(delta["counts"]["lost"], 1)
            self.assertEqual(
                delta["changes"][0]["after"]["replay"], {"status": "confirmed"}
            )
            self.assertEqual(
                proof_delta.compare(profile, new, graph, old, graph)["counts"][
                    "recovered"
                ],
                1,
            )

    def test_local_replay_changes_are_distinct_from_the_function_trace(self):
        for profile, (_, field) in proof_delta.SCHEMAS.items():
            with self.subTest(profile=profile):
                old, graph = fixture(profile)
                row = old[field][0]
                row["replay"] = {"trace": "function"}
                row["obligations"][-1].update(
                    status="refuted", replay={"trace": "first"}
                )
                new = copy.deepcopy(old)
                new[field][0]["obligations"][-1]["replay"] = {"trace": "second"}
                delta = proof_delta.compare(profile, old, graph, new, graph)
                (change,) = delta["changes"]
                self.assertEqual(change["kind"], "changed")
                self.assertEqual(change["before"]["replay"], {"trace": "first"})
                self.assertEqual(change["after"]["replay"], {"trace": "second"})

    def test_row_replay_inheritance_is_unchanged_outside_induction(self):
        for profile, (_, field) in proof_delta.SCHEMAS.items():
            old, graph = fixture(profile)
            new = copy.deepcopy(old)
            new[field][0]["replay"] = {"trace": "function"}
            delta = proof_delta.compare(profile, old, graph, new, graph)
            count = 0 if profile == "induction" else len(old[field][0]["obligations"])
            self.assertEqual(delta["counts"]["changed"], count, profile)
            self.assertEqual(len(delta["changes"]), count, profile)

    def test_shape_ignores_ids_but_not_argument_slots(self):
        old, graph = fixture()
        new_graph = copy.deepcopy(graph)
        node = new_graph["nodes"][0]
        node["params"][0]["id"] = "new-x"
        node["ensures_graph"][0]["id"] = "new-expression"
        node["ensures_graph"][0]["left"]["place"]["root"] = "new-x"
        self.assertEqual(
            proof_delta.compare("body", old, graph, old, new_graph)["changes"], []
        )
        node["params"].append({"id": "y"})
        node["ensures_graph"][0]["left"]["place"]["root"] = "y"
        counts = proof_delta.compare("body", old, graph, old, new_graph)["counts"]
        self.assertEqual(
            (counts["removed"], counts["added"], counts["lost"]), (1, 1, 0)
        )

    def test_reorder_and_changed_clause(self):
        old, graph = fixture()
        graph["nodes"][0]["ensures_graph"].append(clause(2, "second"))
        old["rows"][0]["obligations"].append(
            {"phase": "ensures", "index": 1, "status": "proved"}
        )
        new, new_graph = copy.deepcopy(old), copy.deepcopy(graph)
        new_graph["nodes"][0]["ensures_graph"].reverse()
        result = proof_delta.compare("body", old, graph, new, new_graph)
        self.assertEqual(result["counts"]["moved"], 2)
        new_graph["nodes"][0]["ensures_graph"][0] = clause(3, "third")
        result = proof_delta.compare("body", old, graph, new, new_graph)
        self.assertEqual(
            (result["counts"]["removed"], result["counts"]["added"]), (1, 1)
        )

    def test_duplicate_and_invalid_inputs_fail_closed(self):
        old, graph = fixture()
        bad = copy.deepcopy(old)
        bad["rows"][0]["obligations"].append(
            copy.deepcopy(bad["rows"][0]["obligations"][-1])
        )
        with self.assertRaises(ValueError):
            proof_delta.compare("body", old, graph, bad, graph)
        bad_graph = copy.deepcopy(graph)
        bad_graph["nodes"].append(copy.deepcopy(bad_graph["nodes"][0]))
        with self.assertRaises(ValueError):
            proof_delta.compare("body", old, graph, old, bad_graph)
        with self.assertRaises(ValueError):
            proof_delta.compare("calls", old, graph, old, graph)

    def test_instance_owner_and_induction_site(self):
        report, graph = fixture("calls")
        node = graph["nodes"][0]
        node.update(
            id="instance-old",
            kind="function_instance",
            persistent=False,
            template="f",
            type_arguments=[{"kind": "primitive", "name": "i64"}],
        )
        report["functions"][0]["id"] = "instance-old"
        new, new_graph = copy.deepcopy(report), copy.deepcopy(graph)
        new["functions"][0]["id"] = "instance-new"
        new_graph["nodes"][0]["id"] = "instance-new"
        self.assertEqual(
            proof_delta.compare("calls", report, graph, new, new_graph)["changes"], []
        )
        report, graph = fixture("induction")
        graph["nodes"][0]["body"] = {
            "kind": "call",
            "id": "site",
            "callee": "f",
            "args": [],
        }
        report["functions"][0]["obligations"].insert(
            2,
            {
                "phase": "decrease",
                "index": 0,
                "clause": "site",
                "target": "f",
                "status": "proved",
            },
        )
        new, new_graph = copy.deepcopy(report), copy.deepcopy(graph)
        new_graph["nodes"][0]["body"]["id"] = "moved-site"
        new["functions"][0]["obligations"][2]["clause"] = "moved-site"
        self.assertEqual(
            proof_delta.compare("induction", report, graph, new, new_graph)["changes"],
            [],
        )

    def test_equal_shapes_keep_multiplicity(self):
        old, graph = fixture()
        node = graph["nodes"][0]
        node["ensures_graph"].append(clause(1, "another-id"))
        old["rows"][0]["obligations"].append(
            dict(phase="ensures", index=1, status="proved")
        )
        result = proof_delta.compare("body", old, graph, old, graph)
        self.assertEqual(result["counts"]["unchanged"], 4)
        after, other = fixture()
        with self.assertRaisesRegex(ValueError, "ambiguous"):
            proof_delta.compare("body", old, graph, after, other)


def call(site, target, *args):
    return dict(kind="call", id=site, callee=target, args=list(args))


def edge(site, target, phase, index=0):
    return dict(clause=site, target=target, phase=phase, index=index, status="proved")


def recursive():
    report, graph = fixture("induction")
    f = graph["nodes"][0]
    row = report["functions"][0]
    for owner in ("g", "h", "u"):
        graph["nodes"].append(dict(copy.deepcopy(f), id=owner))
        report["functions"].append(dict(copy.deepcopy(row), id=owner))
    # Traverse in authored dictionary order, not alphabetical key order.
    # An outer call precedes its argument. Only f and g share a component.
    f["body"] = dict(
        kind="binary",
        right=call("outer", "g", call("inner", "h")),
        left=call("last", "f"),
    )
    row["component"] = ["f", "g"]
    row["obligations"][2:2] = [
        edge("outer", "g", "decrease"),
        edge("inner", "h", "dependency", 1),
        edge("last", "f", "decrease", 2),
    ]
    graph["nodes"][1]["body"] = call("back", "f")
    report["functions"][1]["obligations"].insert(2, edge("back", "f", "decrease"))
    return report, graph


class InductionDeltaTests(unittest.TestCase):
    def test_nested_mutual_and_disconnected_calls_can_move(self):
        old, graph = recursive()
        new, other = copy.deepcopy((old, graph))
        other["nodes"].reverse()
        body = other["nodes"][-1]["body"]
        body["left"], body["right"] = body["right"], body["left"]
        slots = new["functions"][0]["obligations"]
        slots[2:5] = [slots[4], slots[2], slots[3]]
        for i, ob in enumerate(slots[2:5]):
            ob["index"] = i
        delta = proof_delta.compare("induction", old, graph, new, other)
        self.assertEqual(delta["counts"]["moved"], 3)
        self.assertEqual(delta["counts"]["unchanged"], 13)
        self.assertEqual(len(delta["changes"]), 3)

    def test_invalid_graph_inventory_refused_even_against_itself(self):
        for fault in (
            "missing", "empty", "wrong_type", "duplicate", "other_owner",
            "contract", "instance", "foreign", "not_function",
        ):
            report, graph = recursive()
            f, g, h, _ = graph["nodes"]
            outer = f["body"]["right"]
            if fault == "missing":
                # This unreported call used to disappear from the inventory.
                h["body"] = {"kind": "call", "callee": "h", "args": []}
            elif fault == "empty":
                h["body"] = call("", "h")
            elif fault == "wrong_type":
                outer["id"] = 1
            elif fault == "duplicate":
                f["body"]["left"]["args"].append(call("inner", "h"))
            elif fault == "other_owner":
                g["body"]["id"] = "last"
                report["functions"][1]["obligations"][2]["clause"] = "last"
            elif fault == "contract":
                h["ensures_graph"][0] = call("contract", "f")
            elif fault == "instance":
                outer["kind"] = "call_instance"
            else:
                if fault == "not_function":
                    graph["nodes"].append(dict(id="absent", kind="record"))
                outer["callee"] = "absent"
                report["functions"][0]["obligations"][2]["target"] = "absent"
            with self.subTest(fault=fault), self.assertRaises(ValueError):
                proof_delta.compare("induction", report, graph, report, graph)

    def test_wrong_report_edge_or_owner_is_not_a_proof_change(self):
        old, graph = recursive()
        for fault in (
            "missing", "extra", "reordered", "late", "owners", "other_owner",
            "index", "boolean", "target", "no_target", "component", "phase",
        ):
            bad = copy.deepcopy(old)
            f, g, _, _ = bad["functions"]
            slots = f["obligations"]
            if fault == "missing":
                slots.pop(3)
            elif fault == "extra":
                slots.insert(4, edge("bogus", "f", "decrease", 3))
            elif fault == "reordered":
                slots[2], slots[3] = slots[3], slots[2]
            elif fault == "late":
                slots.append(slots.pop(4))
            elif fault == "owners":
                bad["functions"].reverse()
            elif fault == "other_owner":
                slots[2], g["obligations"][2] = g["obligations"][2], slots[2]
            elif fault == "index":
                slots[3]["index"] = 0  # Joint ordinal across both phases.
            elif fault == "boolean":
                slots[3]["index"] = True
            elif fault == "target":
                slots[2]["target"] = "f"
            elif fault == "no_target":
                del slots[2]["target"]
            elif fault == "component":
                f["component"] = ["f", "g", "h"]
            elif fault == "phase":
                slots[3]["phase"] = "decrease"
            with self.subTest(fault=fault), self.assertRaises(ValueError):
                proof_delta.compare("induction", old, graph, bad, graph)

    def test_profile_limits(self):
        report, graph = fixture("induction")
        node = graph["nodes"][0]
        slots = report["functions"][0]["obligations"]
        node["body"] = dict(kind="block", statements=[])
        for i in range(125):
            node["body"]["statements"].append(call(str(i), "f"))
            slots.insert(i + 2, edge(str(i), "f", "decrease", i))
        delta = proof_delta.compare("induction", report, graph, report, graph)
        self.assertEqual(delta["counts"]["unchanged"], 128)
        node["body"]["statements"].append(call("over", "f"))
        with self.assertRaisesRegex(ValueError, "obligation limit"):
            proof_delta.compare("induction", report, graph, report, graph)
        report, graph = fixture("induction")
        for _ in range(101):
            graph["nodes"][0]["body"] = dict(child=graph["nodes"][0]["body"])
        with self.assertRaisesRegex(ValueError, "graph limit"):
            proof_delta.compare("induction", report, graph, report, graph)
        graph["nodes"][0]["body"] = dict(values=[0] * 200000)
        with self.assertRaisesRegex(ValueError, "graph limit"):
            proof_delta.compare("induction", report, graph, report, graph)
        graph["nodes"] = [dict(node, id=str(i)) for i in range(33)]
        with self.assertRaisesRegex(ValueError, "callable count"):
            proof_delta.compare("induction", report, graph, report, graph)
