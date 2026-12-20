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
        report["functions"][0]["obligations"].append(
            {
                "phase": "decrease",
                "index": 0,
                "clause": "site",
                "target": "f",
                "status": "proved",
            }
        )
        new, new_graph = copy.deepcopy(report), copy.deepcopy(graph)
        new_graph["nodes"][0]["body"]["id"] = "moved-site"
        new["functions"][0]["obligations"][-1]["clause"] = "moved-site"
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
