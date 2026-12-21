"""Receipt consistency controls shared by the matrix and pair audits."""

from copy import deepcopy
import unittest

import guided_evidence
from matrix import Axis


def example():
    axes = [Axis("first", "bool", 0, 1, ()), Axis("second", "bool", 0, 1, ())]
    node = {"params": [{}, {}], "ensures_graph": [{}], "return_type_id": "i64"}
    data = dict(
        max_cases=4,
        max_probes=4096,
        seed="11400714819323198485",
        attempted=4,
        passed=4,
        filtered=0,
        runtime=0,
        ensures=1,
        steps=77,
        residual_guards=0,
        complete=True,
        total="4",
        mode="product",
        first_runtime=None,
        observation={"outcome": "no_counterexample_observed"},
    )
    return data, axes, node


class GuidedEvidenceTests(unittest.TestCase):
    def test_complete_counterexample_empty_and_overflow(self):
        data, axes, node = example()
        guided_evidence.validate(data, 0, axes, node, 4)
        args = [{"name": a.name, "value": "true"} for a in axes]
        data["passed"] = 3
        data["observation"] = dict(
            outcome="counterexample",
            case_index=3,
            ensures_index=0,
            original=dict(arguments=args, result="1"),
            reduced=dict(arguments=args, result="1"),
            probes=2,
            accepted=0,
            stop="pass_complete",
        )
        guided_evidence.validate(data, 3, axes, node, 4)
        data, axes, node = example()
        axes[0] = Axis("first", "bool", 0, -1, ())
        data.update(
            total="0",
            mode="empty",
            attempted=0,
            passed=0,
            complete=False,
            observation={"outcome": "empty_domain"},
        )
        guided_evidence.validate(data, 4, axes, node, 4)
        axes = [
            Axis(name, "i64", -(2**63), 2**63 - 1, ()) for name in ("first", "second")
        ]
        data.update(
            total=None,
            mode="sample",
            attempted=4,
            passed=4,
            observation={"outcome": "no_counterexample_observed"},
        )
        guided_evidence.validate(data, 4, axes, node, 4)

    def test_rejects_bad_counts_types_total_mode_and_exit(self):
        data, axes, node = example()
        for field, value in (
            ("max_cases", True),
            ("attempted", True),
            ("steps", 1000001),
            ("passed", 3),
            ("complete", 1),
            ("ensures", 2),
            ("total", "04"),
            ("mode", "sample"),
            ("seed", "01"),
            ("seed", "0"),
            ("max_probes", 1),
            ("max_probes", True),
        ):
            with self.subTest(field=field):
                altered = deepcopy(data)
                altered[field] = value
                with self.assertRaises(ValueError):
                    guided_evidence.validate(altered, 0, axes, node, 4)
        with self.assertRaises(ValueError):
            guided_evidence.validate(data, 4, axes, node, 4)

    def test_completed_counts_cannot_exceed_product_or_hide_a_witness(self):
        data, axes, node = example()
        data.update(
            max_cases=6,
            attempted=5,
            passed=4,
            complete=False,
            observation=dict(outcome="deferred", reason="step_budget"),
        )
        with self.assertRaises(ValueError):
            guided_evidence.validate(data, 4, axes, node, 6)
        data, axes, node = example()
        data["observation"]["original"] = {}
        with self.assertRaises(ValueError):
            guided_evidence.validate(data, 0, axes, node, 4)

    def test_rejects_malformed_counterexamples_and_runtime(self):
        data, axes, node = example()
        args = [{"name": a.name, "value": "true"} for a in axes]
        data["passed"] = 3
        data["observation"] = dict(
            outcome="counterexample",
            case_index=3,
            ensures_index=0,
            original=dict(arguments=deepcopy(args), result="1"),
            reduced=dict(arguments=deepcopy(args), result="1"),
            probes=2,
            accepted=0,
            stop="pass_complete",
        )
        for field, value in (
            ("case_index", 2),
            ("ensures_index", 1),
            ("probes", True),
            ("accepted", 3),
            ("stop", "bad"),
        ):
            with self.subTest(field=field):
                altered = deepcopy(data)
                altered["observation"][field] = value
                with self.assertRaises(ValueError):
                    guided_evidence.validate(altered, 3, axes, node, 4)
        data["observation"]["reduced"]["arguments"][0]["value"] = "1"
        with self.assertRaises(ValueError):
            guided_evidence.validate(data, 3, axes, node, 4)
        data, axes, node = example()
        data.update(passed=3, runtime=1, first_runtime=None)
        with self.assertRaises(ValueError):
            guided_evidence.validate(data, 4, axes, node, 4)


if __name__ == "__main__":
    unittest.main()
