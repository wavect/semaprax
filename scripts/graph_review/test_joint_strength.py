"""Cross-check joint strength against deletion of every candidate subset."""

from itertools import combinations, combinations_with_replacement, product
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import contract_order as order
import joint_strength as joint
import review
import strength
from test_strength import node, synthetic


def exhaustive(tests, environments):
    """Use actual omission, independently of failure-set minimization."""
    def admitted(remove):
        return {
            env for env in environments
            if all(test(env) for i, test in enumerate(tests) if i not in remove)
        }

    original = admitted(())
    candidates = [
        i for i in range(len(tests)) if original and admitted((i,)) == original
    ]
    for size in range(1, len(candidates) + 1):
        for removal in combinations(candidates, size):
            extra = admitted(removal) - original
            if extra:
                return candidates, list(removal), min(extra)
    return candidates, None, None


class JointStrength(unittest.TestCase):
    def test_exhaustive_boolean_deletions_in_both_phases(self):
        envs = list(product((False, True), repeat=2))
        tables = [
            lambda e, bits=bits: bool(bits & (1 << (2 * e[0] + e[1])))
            for bits in range(16)
        ]
        for tests in combinations_with_replacement(tables, 3):
            candidates, removal, witness = exhaustive(tests, envs)
            for phase in ("requires", "ensures"):
                post = phase == "ensures"
                model = synthetic(
                    [] if post else tests,
                    tests if post else [],
                    types=("bool",) * (1 if post else 2),
                    result="bool",
                )
                row = joint.analyze(model)["joint"][phase]
                self.assertEqual(row["candidates"], candidates)
                self.assertEqual(row.get("minimum"), removal)
                if witness is None:
                    self.assertNotIn("witness", row)
                else:
                    self.assertEqual(row["status"], "widens")
                    expected = {"args": list(witness)}
                    if post:
                        expected["result"] = expected["args"].pop()
                    self.assertEqual(row["witness"], expected)

    def test_triplicate_and_original_input_restriction(self):
        model = synthetic(
            [lambda e: e[0]] * 3,
            [lambda e: e[0]] * 2,
            types=("bool",),
            result="bool",
        )
        report = joint.analyze(model)
        self.assertEqual(report["individual"], strength.analyze(model))
        self.assertEqual(report["joint"]["requires"]["minimum"], [0, 1, 2])
        self.assertEqual(report["joint"]["ensures"]["status"], "unchanged")

    def test_minimum_size_then_indices_then_first_witness(self):
        x, y = (lambda e: e[0]), (lambda e: e[1])
        # The first eligible valuation fails the later group. A smaller or
        # lexicographically earlier set must displace it on the next input.
        for predicates in ([y, y, x, x], [y, y, x, x, x]):
            model = synthetic(predicates, [], types=("bool", "bool"), result="bool")
            row = joint.analyze(model)["joint"]["requires"]
            self.assertEqual(row["minimum"], [0, 1])
            self.assertEqual(row["witness"], {"args": [True, False]})

    def test_implications_and_masked_failures(self):
        x, y = (lambda e: e[0]), (lambda e: e[1])
        model = synthetic(
            [x, y, lambda e: x(e) and y(e)], [], types=("bool", "bool")
        )
        row = joint.analyze(model)["joint"]["requires"]
        self.assertEqual(row["candidates"], [0, 1, 2])
        self.assertEqual(row["minimum"], [0, 2])
        masked = synthetic([x, lambda e: x(e) or y(e)], [], types=model.types)
        row = joint.analyze(masked)["joint"]["requires"]
        self.assertEqual(row, {"status": "unchanged", "candidates": [1]})

    def test_empty_infeasible_and_no_candidates_are_distinct(self):
        empty = synthetic([lambda _: False], [lambda _: True], types=())
        report = joint.analyze(empty)
        self.assertEqual(report["individual"]["status"], "empty_domain")
        for row in report["joint"].values():
            self.assertEqual(row, {"status": "empty_domain", "candidates": []})
        infeasible = synthetic(
            [], [lambda e: e[0], lambda e: e[1], lambda e: e[1]],
            types=("bool",), result="bool",
        )
        report = joint.analyze(infeasible)
        self.assertEqual(report["individual"]["status"], "infeasible")
        self.assertEqual(report["joint"]["requires"]["status"], "no_candidates")
        self.assertEqual(report["joint"]["ensures"]["minimum"], [1, 2])
        self.assertEqual(
            report["joint"]["ensures"]["witness"], {"args": [True], "result": False}
        )

    def test_signed_endpoints_both_phases(self):
        model = synthetic(
            [lambda e: e[0] != order.HI] * 2,
            [lambda e: e[-1] != order.LO] * 2,
        )
        rows = joint.analyze(model)["joint"]
        self.assertEqual(rows["requires"]["witness"], {"args": [order.HI]})
        self.assertEqual(
            rows["ensures"]["witness"], {"args": [order.LO], "result": order.LO}
        )

    def test_two_full_passes_precharged_and_unsupported_clauses_refused(self):
        model = synthetic([lambda _: True], [], types=("bool",), result="bool")
        with patch.object(strength, "MAX_WORK", 48):
            self.assertEqual(joint.analyze(model)["work_upper"], 48)
        with patch.object(strength, "MAX_WORK", 47), patch.object(
            strength, "analyze", side_effect=AssertionError("started first pass")
        ):
            with self.assertRaisesRegex(ValueError, "budget"):
                joint.analyze(model)
        for phase in ("requires_graph", "ensures_graph"):
            bad = node()
            bad[phase].append(dict(bad[phase][0], kind="call"))
            with self.assertRaises(ValueError):
                joint.analyze(strength.Model(bad))


@unittest.skipUnless(os.environ.get("SPX"), "set SPX for a checked graph")
class Live(unittest.TestCase):
    def test_checked_duplicate_clauses_bind_snapshot_and_tool(self):
        source = b"""module demo;
@id("demo.copy")
fn copy(x: i64) -> i64
    requires x >= 0
    requires x >= 0
    ensures result == x
    ensures result == x
{ x }
@id("demo.main") fn main() -> i64 { 0 }
"""
        compiler = Path(os.environ["SPX"])
        with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR")) as folder:
            path = Path(folder) / "probe.spx"
            path.write_bytes(source)
            run = subprocess.run(
                [
                    sys.executable, "-IB", joint.__file__, "--compiler", compiler,
                    "--source", path, "--function", "demo.copy",
                ],
                capture_output=True,
                timeout=60,
            )
            self.assertEqual(run.returncode, 0, run.stderr)
            report = json.loads(run.stdout)
            self.assertEqual(path.read_bytes(), source)
        self.assertEqual(report["source"], review.digest(source))
        self.assertEqual(report["compiler"], review._file_digest(compiler))
        self.assertRegex(report["graph"], r"^sha256:[a-f0-9]{64}$")
        self.assertEqual(report["authority"], "none")
        pre, post = (report["joint"][phase] for phase in ("requires", "ensures"))
        self.assertEqual(pre["minimum"], [0, 1])
        self.assertEqual(post["minimum"], [0, 1])
        self.assertLess(pre["witness"]["args"][0], 0)
        x = post["witness"]["args"][0]
        self.assertGreaterEqual(x, 0)
        self.assertNotEqual(post["witness"]["result"], x)


if __name__ == "__main__":
    unittest.main()
