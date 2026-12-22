import json
import unittest

import fs_egress_policy as policy


class EgressPolicyTests(unittest.TestCase):
    def setUp(self):
        digest = "sha256:" + "a" * 64
        self.finding = dict(
            source="read",
            sink="write",
            kind="data",
            role="payload",
            branch=None,
            source_expression="r",
            sink_expression="w",
            witness=["r", "w"],
        )
        self.report = dict(
            schema="semaprax.fs-flow.v1",
            authority="none",
            compiler=digest,
            source=digest,
            graph=digest,
            revision=digest,
            inventory=digest,
            function="root",
            sources={"read": "r"},
            sinks={"write": "w"},
            findings=[self.finding],
            unselected_sinks=0,
            nonclaims=policy.NONCLAIMS,
        )
        self.rule = dict(
            source="read",
            sink="write",
            kind="data",
            role="payload",
            branch=None,
            max_witnesses=1,
        )

    def evaluate(self, rules):
        return policy.evaluate(
            self.report,
            json.dumps(
                dict(
                    schema="semaprax.fs-egress-policy.v1", function="root", rules=rules
                )
            ).encode(),
        )

    def test_budget_and_repeated_witness(self):
        self.assertEqual(self.evaluate([])["decision"], "deny")
        allowed = self.evaluate([self.rule])
        self.assertEqual(allowed["decision"], "no_violation")
        self.assertEqual(allowed["routes"][0]["first"], 0)
        self.report["findings"].append(dict(self.finding))
        denied = self.evaluate([self.rule])
        self.assertEqual(denied["routes"][0]["excess"], 1)
        self.assertEqual(
            policy.compare(allowed, denied)[0]["changes"],
            ["count_increased", "new_excess"],
        )

    def test_unused_and_allowance_change(self):
        self.report["findings"] = []
        old = self.evaluate([self.rule])
        self.assertEqual(len(old["unused_rules"]), 1)
        new = self.evaluate([{**self.rule, "max_witnesses": 2}])
        self.assertEqual(policy.compare(old, new)[0]["changes"], ["widened"])
        self.assertEqual(policy.compare(new, old)[0]["changes"], ["tightened"])

    def test_reject_invalid_policy_and_incomplete_report(self):
        for rule in (
            {**self.rule, "max_witnesses": True},
            {**self.rule, "branch": "then"},
            {**self.rule, "source": "*"},
        ):
            with self.assertRaises(ValueError):
                self.evaluate([rule])
        with self.assertRaises(ValueError):
            self.evaluate([self.rule, self.rule])
        with self.assertRaises(ValueError):
            policy.evaluate(self.report, b'{"schema":1,"schema":2}')
        self.report["unselected_sinks"] = 1
        with self.assertRaises(ValueError):
            self.evaluate([])

    def test_mismatch_and_control_site(self):
        self.finding.update(kind="control_site", role="execution", branch="then")
        evaluated = self.evaluate([])
        with self.assertRaises(ValueError):
            policy.compare(evaluated, {**evaluated, "function": "other"})
        self.assertEqual(evaluated["routes"][0]["branch"], "then")


if __name__ == "__main__":
    unittest.main()
