"""Installed paired refinement comparisons with reachable helper calls."""

import importlib.util
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import test_refinement as fixtures  # noqa: E402


def source(
    post="result == x + 1",
    helper_body="identity<i64>(x + 1)",
    helper_post="result == x + 1",
    guard="x >= 0",
):
    return f"""module rates;

@id("lib.identity")
fn identity<T>(v: T) -> T
    ensures result == v
{{
    v
}}

@id("rates.step")
fn step(x: i64) -> i64
    requires {guard}
    requires x <= 100
    ensures {helper_post}
{{
    {helper_body}
}}

@id("rates.rate")
fn rate(x: i64) -> i64
    requires x >= 0
    requires x <= 100
    ensures {post}
{{
    step(x)
}}

@id("app.main")
fn main() -> i64 {{ 0 }}
"""


@unittest.skipUnless(
    fixtures.SPX
    and Path(fixtures.SPX).is_absolute()
    and importlib.util.find_spec("z3"),
    "absolute SPX and local z3-solver required",
)
class LiveCalls(unittest.TestCase):
    setUp = fixtures.Installed.setUp
    run_pair = fixtures.Installed.run_pair

    def test_generic_helper_and_hidden_permission(self):
        old = source()
        new = source(post="result == x + 1 || (x == 37 && result == 909)")
        report = self.run_pair(old, new, 3, "--calls")
        self.assertEqual(report["violations"], ["added_result"])
        dependencies = report["snapshots"]["before"]["dependencies"]
        self.assertEqual(dependencies["edges"]["rates.rate"], ["rates.step"])
        self.assertEqual(
            dependencies["paths"]["rates.step"], ["rates.rate", "rates.step"]
        )
        self.assertTrue(dependencies["instances"])
        self.assertIsNone(dependencies["cycle"])
        added = next(row for row in report["queries"] if row["name"] == "added_result")
        self.assertEqual((added["arguments"], added["value"]), (["37"], "909"))

    def test_helper_body_change_under_weak_contract(self):
        old = source(post="result >= 0", helper_post="result >= 0", helper_body="0")
        new = source(post="result >= 0", helper_post="result >= 0", helper_body="1")
        self.assertEqual(
            self.run_pair(old, new, 0, "--calls", "--equivalent")["status"],
            "compatible",
        )
        self.assertEqual(
            self.run_pair(old, new, 3, "--calls", "--same-return")["violations"],
            ["changed_return"],
        )

    def test_nested_failed_guard_has_concrete_replay(self):
        good = source()
        bad = source(guard="x > 0")
        report = self.run_pair(good, bad, 3, "--calls")
        self.assertEqual(report["status"], "refuted")
        obligations = report["proofs"]["after"]["obligations"]
        replay = next(
            item["replay"] for item in obligations if item["status"] == "refuted"
        )
        self.assertEqual(replay["mode"], "interpreter_trace")
        self.assertEqual(replay["failure"]["function"], "rates.step")
        self.assertEqual(replay["failure"]["phase"], "requires")
        self.assertTrue(replay["trace"])

    def test_receipt_rejects_helper_drift(self):
        old = source()
        report = self.run_pair(old, old, 0, "--calls")
        receipt = self.work / "receipt"
        receipt.write_bytes(fixtures.r.review.encode(report))
        self.run_pair(old, old, 0, "--calls", "--verify", receipt)
        changed = old.replace("identity<i64>(x + 1)", "identity<i64>(1 + x)")
        self.run_pair(old, changed, 2, "--calls", "--verify", receipt)
