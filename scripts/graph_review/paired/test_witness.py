"""Offline and opt-in live controls for paired scalar witnesses."""

import json
import os
from pathlib import Path
import unittest

import witness

SPX = os.getenv("SPX")
HERE = Path(__file__).resolve().parent
FIX = HERE.parents[2] / "benchmarks/cross-language-v1/kodo/mutation_comparison"


class Controls(unittest.TestCase):
    def test_return_and_inconclusive(self):
        def result(value):
            return {"kind": "returned", "type": "i64", "value": value}

        self.assertEqual(witness.distinction(result("1"), result("2")), "different")
        self.assertEqual(witness.distinction(result("1"), result("1")), "same")
        for kind in ("failed", "fuel_exhausted", "call_depth_exceeded"):
            self.assertEqual(
                witness.distinction(result("1"), {"kind": kind}), "inconclusive"
            )
        for val in ("01", "-0", str(2**63), "true"):
            with self.assertRaises(ValueError):
                witness.returned(result(val))

    def test_deterministic_reduction_and_probe_failure(self):
        target, attempts = witness.reduced_input(
            19, lambda x: "different" if x >= 5 else "same"
        )
        self.assertEqual(target, 5)
        self.assertEqual(attempts[0]["input"], "3")
        self.assertLessEqual(len(attempts), 64)
        unchanged, _ = witness.reduced_input(7, lambda _: "inconclusive")
        self.assertEqual(unchanged, 7)


@unittest.skipUnless(SPX, "set SPX for a checked live witness")
class Live(unittest.TestCase):
    def test_survivor_to_generated_checked_assertion(self):
        import tempfile

        with tempfile.TemporaryDirectory() as work:
            full, status = witness.run(
                Path(SPX),
                FIX / "weak-baseline.spx",
                FIX / "weak-survivor.spx",
                FIX / "weak-roots.json",
                "demo.choose",
                Path(work),
                True,
            )
            result = json.loads(full)
            self.assertEqual(status, 0)
            self.assertEqual(
                (
                    result["status"],
                    result["reduced"],
                    result["baseline_value"],
                    result["candidate_value"],
                ),
                ("distinguished", "1", "20", "21"),
            )
            self.assertEqual(result["original"], "3")
            proposal = result["proposal"]
            self.assertEqual(proposal["baseline_outcome"]["kind"], "returned")
            self.assertEqual(proposal["candidate_outcome"]["kind"], "failed")
            self.assertEqual(
                proposal["provenance"], "observed_baseline_not_specification"
            )

    def test_equivalent_candidate_is_not_a_witness(self):
        import tempfile

        with tempfile.TemporaryDirectory() as work:
            work = Path(work)
            baseline = FIX / "weak-baseline.spx"
            candidate = work / "equivalent.spx"
            original = baseline.read_bytes()
            self.assertEqual(original.count(b"x == 0"), 1)
            candidate.write_bytes(original.replace(b"x == 0", b"0 == x"))
            full, status = witness.run(
                Path(SPX),
                baseline,
                candidate,
                FIX / "weak-roots.json",
                "demo.choose",
                work,
            )
            report = json.loads(full)
            self.assertEqual((status, report["status"]), (4, "no_divergence_observed"))
            self.assertNotIn("proposal", report)

    def test_real_precondition_rejection_is_inconclusive(self):
        import tempfile

        with tempfile.TemporaryDirectory() as work:
            work = Path(work)
            source = (FIX / "weak-baseline.spx").read_bytes()
            old = b"fn choose(x: i64) -> i64\n{"
            new = b"fn choose(x: i64) -> i64\n    requires x >= 0\n{"
            self.assertEqual(source.count(old), 1)
            source = source.replace(old, new)
            (work / "probe.spx").write_bytes(source)
            compiler = Path(SPX)
            binary = witness.regression.file_digest(compiler)
            info, node = witness.regression.checked(
                compiler, source, "demo.choose", binary
            )
            guard = witness.regression.evaluate(
                compiler, work, source, info, node, ["-1"]
            )["outcome"]
            self.assertEqual(guard["kind"], "failed")
            self.assertEqual(guard["status"]["domain_id"], "semaprax.contract.v1")
            self.assertEqual(guard["status"]["code"], 1)
            valid = {"kind": "returned", "type": "i64", "value": "20"}
            self.assertEqual(witness.distinction(guard, valid), "inconclusive")
