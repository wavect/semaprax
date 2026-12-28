"""Contract-level controls for lazy operand reachability."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import contract_order as order
import guard_reach
import regression
import review
import strength
from test_api_diff import node
from test_strength import boolean, node as bool_node


def place(root, kind="i64"):
    return dict(
        kind="place",
        type_id=kind,
        ownership_mode="value",
        place=dict(root=root, projections=[]),
    )


def integer(value):
    return dict(kind="int", type_id="i64", ownership_mode="value", value=str(value))


def binary(op, left, right):
    return dict(
        kind="binary",
        op=op,
        left=left,
        right=right,
        type_id="bool",
        ownership_mode="value",
    )


def scalar(*post, pre=()):
    return dict(node("demo.f", requires=pre, ensures=post), result_id="r")


class GuardReach(unittest.TestCase):
    def test_masked_equality_inside_a_rejecting_clause(self):
        equal = binary("==", place("r"), place("p"))
        left = binary("||", binary("||", boolean(False), equal), boolean(True))
        model = scalar(binary("&&", left, binary(">=", place("r"), integer(0))))
        original = guard_reach.analyze(model)
        report = guard_reach.analyze(model, influence=True)
        self.assertEqual(report["work_upper"], 4 * original["work_upper"])
        for old, new in zip(original["guards"], report["guards"], strict=True):
            self.assertEqual(
                old, {k: v for k, v in new.items() if not k.startswith("influence")}
            )
        check, fallback, equality = report["guards"]
        self.assertEqual(equality["status"], "live")
        self.assertEqual(equality["influence"], "masked")
        self.assertNotIn("influence_witness", equality)
        self.assertEqual(
            check["influence_witness"],
            dict(args=[order.LO], result=order.LO, before=False, after=True),
        )
        witness = fallback["influence_witness"]
        self.assertGreaterEqual(witness["result"], 0)
        self.assertNotEqual(witness["result"], witness["args"][0])
        self.assertEqual((witness["before"], witness["after"]), (True, False))

    def test_flip_cannot_promote_skipped_sites_or_bypass_later_failure(self):
        first = binary("&&", boolean(True), boolean(False))
        hidden = binary("||", boolean(False), boolean(False))
        parent = binary("&&", first, hidden)
        report = guard_reach.analyze(scalar(parent, hidden), influence=True)
        outer, inner, nested, later = report["guards"]
        self.assertEqual(outer["status"], "guard_dead")
        self.assertEqual(inner["influence"], "masked")
        self.assertEqual(nested["status"], "blocked_by_parent")
        self.assertEqual(later["status"], "blocked_by_earlier_ensures")
        for row in (outer, nested, later):
            self.assertEqual(row["influence"], "skipped")
            self.assertNotIn("witness", row)
        # Here a flip makes the first clause true, but the second still fails.
        a, b = guard_reach.analyze(scalar(first, hidden), influence=True)["guards"]
        self.assertEqual(a["influence"], "masked")
        self.assertEqual(b["influence"], "skipped")

    def test_negated_boolean_equality_replays_earlier_clauses(self):
        result = place("r", "bool")
        rhs = binary("||", boolean(False), result)
        same = binary("==", rhs, boolean(False))
        negated = dict(
            kind="unary", op="!", value=same, type_id="bool", ownership_mode="value"
        )
        model = dict(bool_node(), ensures_graph=[result, negated])
        (row,) = guard_reach.analyze(model, influence=True)["guards"]
        self.assertEqual(row["influence"], "influential")
        self.assertEqual(
            row["influence_witness"],
            dict(args=[], result=True, before=True, after=False),
        )

    def test_influence_precharges_every_rhs(self):
        tree = boolean(True)
        for _ in range(4):
            tree = binary("&&", boolean(True), tree)
        model = scalar(tree)
        model["params"] = [
            dict(model["params"][0], id=name, name=name) for name in "abc"
        ]
        with self.assertRaisesRegex(ValueError, "influence exceeds valuation budget"):
            guard_reach.analyze(model, influence=True)

    def test_nested_lazy_paths_and_prior_clause_failure(self):
        inner = binary("||", boolean(False), boolean(True))
        outer = binary("&&", boolean(False), inner)
        report = guard_reach.analyze(scalar(outer, inner))
        self.assertEqual(
            report["guards"],
            [
                dict(ensures=0, path=["right"], op="&&", status="guard_dead"),
                dict(
                    ensures=0,
                    path=["right", "right"],
                    op="||",
                    status="blocked_by_parent",
                ),
                dict(
                    ensures=1,
                    path=["right"],
                    op="||",
                    status="blocked_by_earlier_ensures",
                ),
            ],
        )
        empty = guard_reach.analyze(scalar(outer, inner, pre=[boolean(False)]))
        self.assertEqual(empty["domain"], "empty")
        self.assertEqual([g["status"] for g in empty["guards"]], ["empty_domain"] * 3)

    def test_result_must_pass_prior_clause_but_can_fail_current_clause(self):
        result = place("r", "bool")
        post = [
            result,
            binary("||", result, boolean(False)),
            binary("&&", result, boolean(False)),
        ]
        model = dict(bool_node(), ensures_graph=post)
        report = guard_reach.analyze(model)
        dead, live = report["guards"]
        self.assertEqual(dead["status"], "guard_dead")
        self.assertNotIn("witness", dead)
        self.assertEqual(live["status"], "live")
        self.assertEqual(live["witness"], dict(args=[], result=True))
        self.assertEqual(report, guard_reach.analyze(model))

    def test_boolean_equality_negation_and_independent_environments(self):
        arg = place("p", "bool")
        nested = binary("&&", arg, binary("||", arg, boolean(True)))
        negated = dict(
            kind="unary", op="!", value=nested, type_id="bool", ownership_mode="value"
        )
        model = scalar(binary("==", negated, binary("||", arg, boolean(True))))
        model["params"][0]["type_id"] = "bool"
        outer, inner, other = guard_reach.analyze(model)["guards"]
        self.assertEqual(outer["path"], ["left", "value", "right"])
        self.assertEqual(outer["witness"]["args"], [True])
        self.assertEqual(inner["status"], "guard_dead")
        self.assertEqual(other["path"], ["right", "right"])
        self.assertEqual(other["witness"]["args"], [False])

    def test_extremes_and_input_relative_result_gap(self):
        p, r = place("p"), place("r")
        model = scalar(
            binary("==", r, integer(order.HI)),
            binary("&&", binary("<", p, r), boolean(True)),
            pre=[binary("==", p, integer(order.LO))],
        )
        report = guard_reach.analyze(model)
        self.assertEqual(
            report["guards"][0]["witness"], dict(args=[order.LO], result=order.HI)
        )
        self.assertEqual(
            report["work_upper"], strength.analyze(strength.Model(model))["work_upper"]
        )
        gap = scalar(
            binary("<", p, r),
            binary("&&", binary("<", r, integer(2)), boolean(True)),
            pre=[binary(">=", p, integer(0))],
        )
        self.assertEqual(
            guard_reach.analyze(gap)["guards"][0]["witness"], dict(args=[0], result=1)
        )

    def test_hidden_invalid_subtrees_are_refused_even_on_empty_domain(self):
        for invalid in [place("missing"), dict(boolean(True), kind="call"), integer(1)]:
            with self.assertRaises(ValueError):
                guard_reach.analyze(
                    scalar(binary("||", boolean(True), invalid), pre=[boolean(False)])
                )
        with self.assertRaises(ValueError):
            guard_reach.analyze(scalar(pre=[binary("==", place("r"), integer(1))]))

    def test_valuation_budget_refuses_before_reporting_any_guards(self):
        model = scalar(binary("&&", boolean(False), boolean(True)))
        model["params"] = [
            dict(model["params"][0], id=name, name=name) for name in "abcd"
        ]
        with self.assertRaisesRegex(ValueError, "valuation budget"):
            guard_reach.analyze(model)


class Requires(unittest.TestCase):
    def test_rejected_only_and_later_masking(self):
        nonnegative = binary(">=", place("p"), integer(0))
        first = binary("||", nonnegative, binary("==", place("p"), integer(1)))
        report = guard_reach.analyze(scalar(pre=[first]), requires=True)
        self.assertEqual(report["domain"], "nonempty")
        (row,) = report["guards"]
        self.assertEqual(
            row,
            dict(
                requires=0,
                path=["right"],
                op="||",
                status="live",
                witness=dict(args=[order.LO]),
                reach_domain="rejected_only",
                influence="influential",
                influence_witness=dict(args=[order.LO], before=False, after=True),
            ),
        )
        masked = guard_reach.analyze(scalar(pre=[first, nonnegative]), requires=True)
        (later,) = masked["guards"]
        self.assertEqual(later["reach_domain"], "rejected_only")
        self.assertEqual(later["influence"], "masked")
        self.assertNotIn("influence_witness", later)

    def test_empty_domain_tracks_only_ordinary_hits(self):
        skipped = binary("||", boolean(False), boolean(True))
        failure = binary("&&", boolean(True), boolean(False))
        pre = [binary("&&", failure, skipped), skipped]
        model = dict(bool_node(), requires_graph=pre)
        report = guard_reach.analyze(model, requires=True)
        self.assertEqual(report["domain"], "empty")
        outer, live, child, later = report["guards"]
        self.assertEqual(live["witness"], dict(args=[]))
        self.assertEqual(
            live["influence_witness"], dict(args=[], before=False, after=True)
        )
        self.assertEqual(live["reach_domain"], "rejected_only")
        self.assertEqual(outer["status"], "guard_dead")
        self.assertEqual(child["status"], "blocked_by_parent")
        self.assertEqual(later["status"], "blocked_by_earlier_requires")
        for row in (outer, child, later):
            self.assertEqual(row["influence"], "skipped")
            self.assertNotIn("witness", row)
            self.assertNotIn("reach_domain", row)

    def test_mixed_and_admitted_reach_across_boolean_ancestors(self):
        arg = place("p", "bool")
        one = binary("&&", boolean(True), arg)
        negated = dict(
            kind="unary", op="!", value=one, type_id="bool", ownership_mode="value"
        )
        two = binary("||", boolean(False), boolean(True))
        model = scalar(boolean(False), pre=[binary("==", negated, boolean(False)), two])
        model["params"][0]["type_id"] = "bool"
        report = guard_reach.analyze(model, requires=True)
        self.assertEqual(report, guard_reach.analyze(model, requires=True))
        first, second = report["guards"]
        self.assertEqual(first["reach_domain"], "both")
        self.assertEqual(first["path"], ["left", "value", "right"])
        self.assertEqual(second["reach_domain"], "admitted_only")
        self.assertEqual(
            second["influence_witness"], dict(args=[True], before=True, after=False)
        )
        empty = guard_reach.analyze(scalar(), requires=True)
        self.assertEqual((empty["domain"], empty["guards"]), ("nonempty", []))

    def test_precharge_and_full_validation_before_any_input(self):
        tree = boolean(True)
        for _ in range(4):
            tree = binary("&&", boolean(True), tree)
        model = scalar(pre=[tree])
        baseline = guard_reach.analyze(model)["work_upper"]
        self.assertEqual(
            guard_reach.analyze(model, requires=True)["work_upper"], 5 * baseline
        )
        model["params"] = [
            dict(model["params"][0], id=name, name=name) for name in "abc"
        ]
        with patch.object(guard_reach, "product", side_effect=AssertionError):
            with self.assertRaisesRegex(ValueError, "influence exceeds valuation budget"):
                guard_reach.analyze(model, requires=True)
            invalid = binary("||", boolean(True), dict(boolean(True), kind="call"))
            for bad in [
                scalar(invalid, pre=[boolean(False)]),
                scalar(pre=[boolean(False), invalid]),
                scalar(pre=[binary("==", place("r"), integer(1))]),
            ]:
                with self.assertRaises(ValueError):
                    guard_reach.analyze(bad, requires=True)

    def test_legacy_report_bytes(self):
        post = binary("&&", boolean(True), place("r", "bool"))
        model = dict(bool_node(), ensures_graph=[post])
        snapshot = dict(revision="r", functions={"probe": {}})
        checked = snapshot, {"probe": model}, {}
        with (
            patch.object(review, "read", return_value=b"s"),
            patch.object(review, "compile_snapshot", return_value=(b"g", "compiler")),
            patch.object(review, "_file_digest", return_value="compiler"),
            patch.object(guard_reach.impact, "checked", return_value=checked),
        ):
            for version in (1, 2):
                row = dict(
                    ensures=0,
                    path=["right"],
                    op="&&",
                    status="live",
                    witness=dict(args=[], result=False),
                )
                if version == 2:
                    row.update(
                        influence="influential",
                        influence_witness=dict(
                            args=[], result=False, before=False, after=True
                        ),
                    )
                expected = dict(
                    schema=f"semaprax.guard-reach.v{version}",
                    authority="none",
                    profile="semaprax.integer-order.v1",
                    compiler="compiler",
                    source=review.digest(b"s"),
                    graph=review.digest(b"g"),
                    revision="r",
                    function="probe",
                    domain="nonempty",
                    guards=[row],
                    work_upper=27 * version,
                )
                actual = guard_reach.generate(
                    None, None, "probe", influence=version == 2
                )
                self.assertEqual(review.encode(actual), review.encode(expected))


@unittest.skipUnless(os.environ.get("SPX"), "set SPX for checked graph and interpreter")
class Live(unittest.TestCase):
    def setUp(self):
        root = tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR"))
        self.addCleanup(root.cleanup)
        self.path = Path(root.name) / "probe.spx"
        self.compiler = Path(os.environ["SPX"])

    def run_review(self, clause, body, *, influence=False, requires=False, pre="x >= 0"):
        self.path.write_bytes(
            f"""module demo;
@id("demo.copy")
fn copy(x: i64) -> i64
requires {pre}
ensures {clause}
{{ {body} }}
@id("demo.main") fn main() -> i64 {{ 0 }}
""".encode()
        )
        return subprocess.run(
            [
                sys.executable,
                "-IB",
                guard_reach.__file__,
                "--compiler",
                self.compiler,
                "--source",
                self.path,
                "--function",
                "demo.copy",
                *(["--influence"] if influence else []),
                *(["--requires"] if requires else []),
            ],
            capture_output=True,
            timeout=90,
        )

    def test_requires_rejected_only_in_checked_snapshot(self):
        pre = "x >= 0 || x == 1"
        result = self.run_review("result == x", "x", requires=True, pre=pre)
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)
        self.assertEqual(report["schema"], "semaprax.guard-reach.v3")
        self.assertEqual(report["source"], review.digest(self.path.read_bytes()))
        self.assertEqual(report["compiler"], review._file_digest(self.compiler))
        (row,) = report["guards"]
        self.assertEqual(row["reach_domain"], "rejected_only")
        self.assertEqual(
            row["influence_witness"], dict(args=[order.LO], before=False, after=True)
        )
        repeat = self.run_review("result == x", "x", requires=True, pre=pre)
        self.assertEqual((repeat.returncode, repeat.stdout), (0, result.stdout))
        refused = self.run_review("x + 1 > 0", "x", requires=True, pre=pre)
        self.assertEqual((refused.returncode, refused.stdout), (1, b""))
        self.assertIn(b"outside comparison fragment", refused.stderr)

    def test_influence_of_nested_equality_and_nonnegative_result(self):
        clause = "((false || result == x) || true) && result >= 0"
        result = self.run_review(clause, "0", influence=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)
        self.assertEqual(report["schema"], "semaprax.guard-reach.v2")
        check, fallback, equality = report["guards"]
        self.assertEqual(equality["path"], ["left", "left", "right"])
        self.assertEqual(equality["status"], "live")
        self.assertEqual(equality["influence"], "masked")
        for row in (check, fallback):
            self.assertEqual(row["influence"], "influential")
            witness = row["influence_witness"]
            self.assertGreaterEqual(witness["args"][0], 0)
            self.assertEqual(witness["before"], witness["result"] >= 0)
            self.assertNotEqual(witness["before"], witness["after"])

    def test_guard_and_body_are_independent(self):
        wrong = dict(kind="returned", type="i64", value="0")
        correct = dict(kind="returned", type="i64", value="7")
        for guard, body, status, expected in [
            ("x >= 0", "0", "guard_dead", wrong),
            ("x < 0", "0", "live", regression.POST),
            ("x < 0", "x", "live", correct),
        ]:
            with self.subTest(guard=guard, body=body):
                result = self.run_review(f"{guard} || result == x", body)
                self.assertEqual(result.returncode, 0, result.stderr)
                report = json.loads(result.stdout)
                self.assertEqual(report["schema"], "semaprax.guard-reach.v1")
                self.assertEqual(report["function"], "demo.copy")
                (row,) = report["guards"]
                self.assertNotIn("influence", row)
                self.assertEqual(row["path"], ["right"])
                self.assertEqual(row["status"], status)
                self.assertEqual("witness" in row, status == "live")
                observed = regression.evaluate(
                    self.compiler,
                    self.path.parent,
                    self.path.read_bytes(),
                    dict(revision=report["revision"]),
                    node("demo.copy", name="copy"),
                    ["7"],
                )
                self.assertEqual(observed["outcome"], expected)

    def test_unsupported_guard_has_no_report(self):
        for mode in (False, True):
            result = self.run_review("x + 1 > 0 || result == x", "x", influence=mode)
            self.assertEqual((result.returncode, result.stdout), (1, b""))
            self.assertIn(b"outside comparison fragment", result.stderr)


if __name__ == "__main__":
    unittest.main()
