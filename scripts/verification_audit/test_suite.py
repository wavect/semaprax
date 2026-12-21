"""Contract suite controls and optional installed compiler exercises."""

import itertools
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import suite


def event(function, outcome="passed"):
    return dict(
        function=function, phase="ensures", clause="c." + function, outcome=outcome
    )


def example():
    return dict(
        inventory=dict(
            status="complete",
            functions=dict(
                status="complete",
                rows=[
                    dict(id=key, coverage="inventoried", requires=0, ensures=1)
                    for key in ("test.a", "test.b", "provider")
                ],
            ),
        ),
        check=dict(status="accepted"),
        cases=dict(
            rows=[
                dict(id=key, outcome="returned", detail={"type": "i64", "value": "0"})
                for key in ("test.a", "test.b")
            ]
        ),
        reached=dict(
            status="complete",
            total_obligations=3,
            unobserved=[],
            rows=[
                dict(
                    id=key,
                    status="complete",
                    dropped=0,
                    events=[event("provider"), event("provider"), event(key)],
                )
                for key in ("test.a", "test.b")
            ],
        ),
    )


class Reduction(unittest.TestCase):
    def test_exact_cover_instead_of_largest_first(self):
        # Greedy first choice leaves two separate uncovered bits.
        masks = {"a": 0b001111, "b": 0b010011, "c": 0b101100}
        self.assertEqual(suite.minimum_cover(masks, 1), ["b", "c"])
        self.assertEqual(suite.minimum_cover(masks, 2), ["a", "b", "c"])

    def test_preserve_existing_support_below_policy_and_resolve_ties(self):
        masks = {"z": 1, "b": 1, "a": 1, "q": 2, "c": 0}
        self.assertEqual(suite.minimum_cover(masks, 1), ["a", "q"])
        self.assertEqual(suite.minimum_cover(masks, 2), ["a", "b", "q"])
        self.assertEqual(suite.minimum_cover(masks, 16), ["a", "b", "q", "z"])
        self.assertEqual(suite.minimum_cover({"unused": 0}, 1), [])

    def test_all_three_root_three_clause_matrices(self):
        # Independent exhaustive enumeration of multiplicities and smallest witnesses.
        for masks in itertools.product(range(8), repeat=3):
            sets = [{k for k in range(3) if v & (1 << k)} for v in masks]
            for minimum in (1, 2, 3):

                def counts(keys):
                    return [
                        min(minimum, sum(i in sets[k] for k in keys)) for i in range(3)
                    ]

                target = counts(range(3))
                expected = next(
                    list(group)
                    for n in range(4)
                    for group in itertools.combinations(range(3), n)
                    if counts(group) == target
                )
                self.assertEqual(
                    suite.minimum_cover(dict(enumerate(masks)), minimum), expected
                )

    def test_case_ceiling(self):
        masks = {str(i): 1 << i for i in range(16)}
        self.assertEqual(suite.minimum_cover(masks, 1), sorted(masks))
        with self.assertRaises(ValueError):
            suite.minimum_cover(masks | {"overflow": 1}, 1)


class Attribution(unittest.TestCase):
    def test_repeated_hits_and_unique_support(self):
        a = example()
        a["reached"]["rows"][1]["events"] = [event("test.b")]
        report = suite.project(a, 2)
        self.assertEqual(report["decision"], "gaps")
        self.assertEqual(report["minimum_roots"], ["test.a"])
        self.assertEqual(report["rows"][0]["events"][0], dict(index=0, passed=2))
        self.assertEqual(report["rows"][0]["lost"], [0])
        self.assertEqual(report["rows"][0]["below_after_removal"], [])
        self.assertEqual(report["counts"]["single_root"], 1)
        self.assertEqual(report["counts"]["below_minimum"], 1)

    def test_removal_breaks_threshold_without_losing_reach(self):
        report = suite.project(example(), 2)
        self.assertEqual(report["decision"], "covered")
        for root in report["rows"]:
            self.assertEqual(root["lost"], [])
            self.assertEqual(root["below_after_removal"], [0])

    def test_failed_or_truncated_prefix_never_supports_a_clause(self):
        for state in ("failed", "aborted", "truncated", "missing", "unsupported"):
            a = example()
            trace = a["reached"]["rows"][0]
            if state == "truncated":
                trace.update(status="truncated", dropped=10)
            elif state == "missing":
                a["reached"]["rows"].pop(0)
                # Losing the only trace of test.a must not erase the clause.
                with self.assertRaisesRegex(ValueError, "inventory mismatch"):
                    suite.project(a, 1)
                a["reached"]["unobserved"] = [event("test.a")]
            elif state == "unsupported":
                a["cases"]["rows"][0]["outcome"] = "unsupported"
            else:
                trace["events"][-1] = event("test.a", state)
                a["cases"]["rows"][0]["outcome"] = "postcondition_failed"
            report = suite.project(a, 1)
            self.assertEqual(report["decision"], "incomplete")
            self.assertEqual(report["clauses"][0]["supported_by"], ["test.b"])
            self.assertEqual(report["rows"][1]["lost"], [0])
            self.assertEqual(report["minimum_roots"], ["test.b"])

    def test_unreached_clause_preserved(self):
        a = example()
        for row in a["reached"]["rows"]:
            row["events"] = row["events"][-1:]
        a["reached"]["unobserved"] = [event("provider")]
        report = suite.project(a, 1)
        self.assertEqual(report["decision"], "gaps")
        self.assertFalse(report["clauses"][0]["reached"])
        self.assertEqual(report["counts"]["uncovered"], 1)
        self.assertEqual(report["minimum_roots"], [])
        a["inventory"]["functions"]["rows"].pop()
        a["reached"].update(unobserved=[], total_obligations=2)
        self.assertEqual(suite.project(a, 1)["decision"], "no_provider_clauses")

    def test_inventory_and_identity_refusals(self):
        for threshold in (0, -1, True, 17):
            with self.assertRaises(ValueError):
                suite.project(example(), threshold)
        a = example()
        a["inventory"]["functions"]["rows"][0]["ensures"] = 2
        with self.assertRaises(ValueError):
            suite.project(a, 1)
        a = example()
        a["reached"]["rows"][1]["id"] = "test.a"
        with self.assertRaises(ValueError):
            suite.project(a, 1)
        a = example()
        a["cases"]["rows"] = []
        with self.assertRaises(ValueError):
            suite.project(a, 1)


MODULE = b"""module demo;

@id("demo.next")
fn next(x: i64) -> i64
    requires x >= 0
    ensures result == x + 1
{
    x + 1
}

@id("test.a")
fn first() -> i64
    ensures result == 6
{
    next(2) + next(2)
}

@id("test.b")
fn second() -> i64
    ensures result == 5
{
    next(4)
}

@id("app.main")
fn main() -> i64 { 0 }
"""


@unittest.skipUnless(
    os.environ.get("SPX") and os.environ.get("SEMAPRAX_AUDIT_SCRATCH"),
    "explicit tools required",
)
class Installed(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory(dir=os.environ["SEMAPRAX_AUDIT_SCRATCH"])
        self.addCleanup(scratch.cleanup)
        self.work = Path(scratch.name)
        self.source = self.work / "demo.spx"
        self.source.write_bytes(MODULE)
        self.roots = self.work / "roots.json"
        self.roots.write_bytes(b'["test.b","test.a"]\n')
        self.prior = self.work / "receipt.json"

    def invoke(self, code, *extra, assertions=True):
        result = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                suite.__file__,
                "--compiler",
                os.environ["SPX"],
                "--source",
                self.source,
                "--roots",
                self.roots,
                "--scratch",
                self.work,
                "--strict",
                *(["--assertions"] if assertions else []),
                *extra,
            ],
            capture_output=True,
            timeout=120,
        )
        self.assertEqual(
            result.returncode, code, (result.stdout[:300], result.stderr[:300])
        )
        if code == 1:
            self.assertEqual(result.stdout, b"")
            self.assertTrue(result.stderr)
            return
        self.assertFalse(result.stderr)
        return json.loads(result.stdout)

    def test_nonzero_return_requires_explicit_assertion_policy(self):
        report = self.invoke(3, assertions=False)
        self.assertEqual(report["success_policy"], "zero")
        self.assertEqual(report["minimum_roots"], [])
        self.assertEqual(report["counts"]["clean"], 0)
        self.assertEqual(report["counts"]["covered"], 0)
        self.assertEqual([r["returned"] for r in report["rows"]], ["6", "5"])
        self.prior.write_bytes(suite.review.encode(report))
        self.invoke(1, "--verify", self.prior)

    def test_distinct_roots_replay_and_policy(self):
        report = self.invoke(0)
        self.assertEqual(report["counts"]["providers"], 2)
        self.assertEqual(report["minimum_roots"], ["test.a"])
        self.assertEqual([x["id"] for x in report["rows"]], ["test.a", "test.b"])
        self.assertEqual(
            sum(event["passed"] for event in report["rows"][0]["events"]), 5
        )
        self.prior.write_bytes(suite.review.encode(report))
        short = self.invoke(0, "--brief", "--verify", self.prior)
        self.assertEqual(
            short["evidence"], suite.review.digest(self.prior.read_bytes())
        )
        self.assertEqual(short["decision"], "covered")
        both = self.invoke(0, "--min-roots", "2")
        self.assertEqual(both["minimum_roots"], ["test.a", "test.b"])
        gaps = self.invoke(3, "--min-roots", "3")
        self.assertEqual(gaps["counts"]["below_minimum"], 2)
        self.invoke(1, "--min-roots", "2", "--verify", self.prior)
        self.assertEqual(self.source.read_bytes(), MODULE)

    def test_failed_assertion_and_unsupported_id(self):
        self.source.write_bytes(MODULE.replace(b"result == 5", b"result == 8"))
        report = self.invoke(3)
        self.assertEqual(report["decision"], "incomplete")
        self.assertFalse(report["rows"][1]["clean"])
        self.assertEqual(len(report["rows"][0]["lost"]), 2)
        self.assertEqual(report["counts"]["single_root"], 2)
        self.assertEqual(report["minimum_roots"], ["test.a"])
        self.roots.write_bytes(b'["absent"]')
        unsupported = self.invoke(3)
        self.assertEqual(unsupported["counts"]["clean"], 0)
        self.assertEqual(unsupported["minimum_roots"], [])

    def test_stale_inputs_and_duplicate_root(self):
        self.prior.write_bytes(suite.review.encode(self.invoke(0)))
        self.source.write_bytes(MODULE + b"\n")
        self.invoke(1, "--verify", self.prior)
        self.source.write_bytes(MODULE)
        self.roots.write_bytes(b'["test.a","test.b"]')
        self.invoke(1, "--verify", self.prior)
        self.roots.write_bytes(b'["test.a","test.a"]')
        self.invoke(1)
