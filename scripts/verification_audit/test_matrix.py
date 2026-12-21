"""Focused matrix controls. Real execution requires explicit host tools."""

import io
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

import matrix as m


def inputs(lo, hi, holes=()):
    return m.Axis("x", "i64", lo, hi, tuple(holes))


CLEAN = {"outcome": "no_counterexample_observed"}


def row(result, kind="candidate"):
    lanes = {key: {"status": "observed", "outcome": result} for key in m.b.LANES}
    return dict(kind=kind, decision=m.b.decision(lanes), lanes=lanes)


class Cases(unittest.TestCase):
    def test_interaction_selection(self):
        for axes in ([], [inputs(0, -1)], [inputs(1, 3, [2])]):
            observation = (
                {"outcome": "empty_domain"} if axes and not axes[0].size else CLEAN
            )
            mode, probes, witness = m.plan(axes, observation, 4, 2)
            selected, _ = m.select_interactions(
                axes, probes, dict(mode=mode, witness=witness), 4, 4
            )
            self.assertEqual(selected, probes)
        axes = [inputs(0, 100)]
        mode, probes, _ = m.plan(axes, CLEAN, 8, 2)
        for witness in (["39"], ["100"]):
            chosen, _ = m.select_interactions(
                axes, probes, dict(mode=mode, witness=witness), 8, 2
            )
            self.assertEqual(chosen[0], ("candidate", witness))
            self.assertEqual(chosen[8:], probes[8:])
            self.assertEqual(len({tuple(args) for _, args in chosen[:8]}), 8)
        for value in (True, 1, 5, 2.0):
            with self.assertRaisesRegex(ValueError, "strength"):
                m.audit(None, None, None, None, None, "id", strength=value)

    def test_interaction_credit_requires_all_lanes(self):
        axes = [inputs(0, 1)] * 4
        _, goals = m.interaction_plan.plan(axes, 1, False, 4)
        good = row({"returned": "1"}) | dict(arguments=["0"] * 4)
        altered = row({"returned": "1"}) | dict(arguments=["1"] * 4)
        for lane in (
            {"status": "missing"},
            {"status": "observed", "outcome": {"returned": "0"}},
        ):
            altered["lanes"]["native"] = lane
            summary = m.coverage(
                axes,
                [good, altered, good | dict(kind="control", arguments=["1"] * 4)],
                goals,
                4,
            )
            self.assertEqual([x["covered"] for x in summary["levels"]], [4, 6, 4, 1])
            self.assertEqual([x["planned"] for x in summary["levels"]], [8, 12, 8, 2])
            self.assertIsNone(summary["first_failure"])
        control = altered | dict(kind="control")
        self.assertEqual(
            m.coverage(axes, [control], goals, 4)["levels"][-1]["planned"], 0
        )

    def test_exact_product_with_exclusion_and_separate_controls(self):
        flag = m.Axis("flag", "bool", 0, 1, ())
        mode, probes, witness = m.plan([inputs(2, 4, [3]), flag], CLEAN, 4, 3)
        self.assertEqual(mode, "complete")
        self.assertIsNone(witness)
        self.assertEqual(
            probes,
            [
                ("candidate", ["2", "false"]),
                ("candidate", ["2", "true"]),
                ("candidate", ["4", "false"]),
                ("candidate", ["4", "true"]),
                ("control", ["3", "false"]),
                ("control", ["1", "false"]),
                ("control", ["5", "false"]),
            ],
        )

    def test_excluded_extrema_do_not_count_twice(self):
        data = dict(
            parameter="x", type="i64", min="2", max="3", excluded=["1", "4"], size="2"
        )
        param = dict(name="x", type_id="i64", ownership_mode="value")
        axis = m.Axis.read(param, data)
        self.assertEqual(
            m.plan([axis], CLEAN, 8, 8)[1],
            [
                ("candidate", ["2"]),
                ("candidate", ["3"]),
                ("control", ["1"]),
                ("control", ["4"]),
            ],
        )
        for changes in (
            dict(size="4"),
            dict(parameter="y"),
            dict(type="bool"),
            dict(excluded=["4", "1"]),
            dict(excluded=["2"]),
        ):
            with self.assertRaises(ValueError):
                m.Axis.read(param, data | changes)

    def test_empty_and_unit(self):
        self.assertEqual(
            m.plan([], CLEAN, 1, 0), ("complete", [("candidate", [])], None)
        )
        self.assertEqual(
            m.plan([inputs(0, -1)], {"outcome": "empty_domain"}, 1, 1),
            ("empty", [], None),
        )
        self.assertEqual(m.decide([], {}), "empty_domain")

    def test_first_witness_retained_and_checked(self):
        obs = dict(
            outcome="counterexample",
            reduced=dict(arguments=[dict(name="x", value="7")]),
        )
        mode, rows, witness = m.plan([inputs(-101, 1_000)], obs, 1, 0)
        self.assertEqual(
            (mode, rows, witness), ("sampled", [("candidate", ["7"])], ["7"])
        )
        for axes in ([inputs(1, 6)], [inputs(0, 8, [7])], []):
            with self.assertRaises(ValueError):
                m.plan(axes, obs, 3, 0)

    def test_large_product_and_exact_literal(self):
        mode, rows, _ = m.plan([inputs(m.LOW, m.HIGH)] * 8, CLEAN, 16, 8)
        self.assertEqual(mode, "sampled")
        self.assertEqual(len({tuple(args) for _, args in rows}), 16)
        self.assertTrue(all(kind == "candidate" for kind, _ in rows))
        self.assertEqual(
            m.call(dict(name="foo", return_type_id="i64"), [str(m.LOW)]),
            "foo((-9223372036854775807 - 1))",
        )

    def test_budget_and_shapes(self):
        for x in ("-0", "0e1", True, str(1 << 63), "1); malicious("):
            with self.assertRaises(ValueError):
                m.number("i64", x)
        with self.assertRaises(ValueError):
            m.number("bool", "1")
        with tempfile.TemporaryDirectory() as name:
            for a, b in [(0, 0), (17, 1), (2, -1), (1, 9), (True, 1)]:
                with self.assertRaisesRegex(ValueError, "budget"):
                    m.audit(*([Path(name)] * 5), "probe.x", a, b)

    def test_no_false_success(self):
        detail = dict(mode="complete", guided_exit=0, witness=None)
        good = row({"returned": "1"})
        bad = row({"failure": "ensures"})
        rejected = row({"failure": "requires"}, "control")
        self.assertEqual(m.decide([good, rejected], detail), "agreed_return")
        self.assertEqual(m.decide([bad], detail), "agreed_failure")
        self.assertEqual(m.decide([good], detail | dict(mode="sampled")), "incomplete")
        self.assertEqual(m.decide([good], detail | dict(guided_exit=4)), "incomplete")
        for changed in (good | dict(kind="control"), bad | dict(kind="control")):
            self.assertEqual(m.decide([good, changed], detail), "disagreement")
        self.assertEqual(m.decide([good], detail | dict(witness=["0"])), "disagreement")
        self.assertEqual(
            m.decide([bad, dict(decision="incomplete")], detail), "incomplete"
        )
        self.assertEqual(
            m.decide([bad, dict(decision="disagreement")], detail), "disagreement"
        )

    def test_exact_replay_before_brief_and_strict_decision(self):
        report = dict(
            function="probe.step",
            mode="complete",
            witness=None,
            rows=[row({"failure": "ensures"})],
            decision="agreed_failure",
        )
        raw = m.review.encode(report)
        with (
            tempfile.TemporaryDirectory() as name,
            patch.object(m, "audit", return_value=report),
        ):
            archived = Path(name) / "archive"
            args = [
                item
                for k in ("compiler", "source", "scratch", "clang", "node")
                for item in ("--" + k, name)
            ] + [
                "--function",
                "probe.step",
                "--brief",
                "--verify",
                str(archived),
                "--strict",
            ]
            for payload, expected in (
                (raw, 1),
                (raw[:-1], 2),
                (raw.replace(b"step", b"old"), 2),
            ):
                archived.write_bytes(payload)
                output, errors = io.BytesIO(), io.StringIO()
                with (
                    patch.object(sys, "stdout", io.TextIOWrapper(output)),
                    patch.object(sys, "stderr", errors),
                ):
                    self.assertEqual(m.main(args), expected)
                    if expected == 2:
                        self.assertEqual(output.getvalue(), b"")
                        self.assertIn("evidence mismatch", errors.getvalue())
                    else:
                        self.assertEqual(
                            m.check.parse_json(output.getvalue())["evidence"],
                            m.review.digest(raw),
                        )


@unittest.skipUnless(
    all(os.environ.get(k) for k in ("SPX", "CLANG", "NODE")), "explicit tools required"
)
class Installed(unittest.TestCase):
    def test_three_way_failure_and_replay(self):
        provider = (
            m.HERE.parents[1]
            / "benchmarks/cross-language-v1/intent/triple-provider.spx"
        )

        def run(*options):
            args = [
                "--compiler",
                self.compiler,
                "--source",
                provider,
                "--scratch",
                self.work,
                "--clang",
                self.clang,
                "--node",
                self.node,
                "--function",
                "triple.edge",
                "--max-cases",
                "4",
                "--max-controls",
                "1",
                "--strict",
                *options,
            ]
            output, errors = io.BytesIO(), io.StringIO()
            with (
                patch.object(sys, "stdout", io.TextIOWrapper(output)),
                patch.object(sys, "stderr", errors),
            ):
                result = m.main(list(map(str, args)))
                if result == 2:
                    self.assertIn("evidence mismatch", errors.getvalue())
                    self.assertEqual(output.getvalue(), b"")
                    return None
                self.assertEqual(result, 1, errors.getvalue())
                return m.check.parse_json(output.getvalue())

        ordinary = run()
        self.assertEqual(ordinary["decision"], "incomplete")
        self.assertEqual(
            [r["decision"] for r in ordinary["rows"]],
            ["agreed_return"] * 4 + ["agreed_failure"],
        )
        options = ("--strength", "3")
        report = run(*options)
        self.assertEqual(report["decision"], "agreed_failure")
        self.assertIsNone(report["witness"])
        self.assertEqual(
            report["first_failure"],
            dict(arguments=["99", "true", "true"], outcome=m.b.contract(2)),
        )
        self.assertEqual(
            report["levels"][-1], dict(size=3, obligations=16, planned=4, covered=3)
        )
        receipt = self.work / "receipt.json"
        receipt.write_bytes(m.review.encode(report))
        replay = ("--verify", receipt, "--brief")
        self.assertEqual(run(*options, *replay), m.brief(report, receipt.read_bytes()))
        self.assertIsNone(run("--strength", "4", *replay))
        report["levels"][-1]["covered"] += 1
        receipt.write_bytes(m.review.encode(report))
        self.assertIsNone(run(*options, *replay))

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.work = Path(tmp.name)
        self.provider = self.work / "provider.spx"
        self.compiler = Path(os.environ["SPX"])
        self.clang = Path(os.environ["CLANG"])
        self.node = Path(os.environ["NODE"])

    def examine(self, expr, guard="x == 40001", controls=0, node=None):
        self.provider.write_text(f"""module probe;
@id("probe.step")
fn step(x: i64) -> i64
    requires {guard}
    ensures result == x + 1
{{
    {expr}
}}
""")
        before = self.provider.read_bytes()
        result = m.audit(
            self.compiler,
            self.provider,
            self.work,
            self.clang,
            node or self.node,
            "probe.step",
            3,
            controls,
        )
        self.assertEqual(list(self.work.iterdir()), [self.provider])
        self.assertEqual(self.provider.read_bytes(), before)
        return result

    def test_good_controls_and_exact_replay(self):
        first = self.examine("x + 1", controls=2)
        self.assertEqual(first["decision"], "agreed_return", first)
        self.assertEqual(first["mode"], "complete")
        self.assertEqual(first["source"], m.review.digest(self.provider.read_bytes()))
        self.assertEqual(
            [x["arguments"] for x in first["rows"]], [["40001"], ["40000"], ["40002"]]
        )
        for index, observed in enumerate(first["rows"]):
            expected = m.b.scalar("40002") if index == 0 else m.b.contract(1)
            for lane in m.b.LANES:
                self.assertEqual(observed["lanes"][lane]["outcome"], expected)
        self.assertEqual(
            m.review.encode(first), m.review.encode(self.examine("x + 1", controls=2))
        )

    def test_failed_body_and_missing_tool(self):
        result = self.examine("x")
        self.assertEqual(result["decision"], "agreed_failure", result)
        self.assertEqual(result["witness"], ["40001"])
        for lane in result["rows"][0]["lanes"].values():
            self.assertEqual(lane["outcome"], m.b.contract(2))
        partial = self.examine("x + 1", node=self.work / "absent")
        self.assertEqual(partial["decision"], "incomplete")
        self.assertEqual(partial["rows"][0]["lanes"]["wasm"]["status"], "unavailable")

    def test_empty_and_invalid_input(self):
        empty = self.examine("x", guard="x > 5 && x < 5")
        self.assertEqual(empty["decision"], "empty_domain")
        self.assertEqual(empty["rows"], [])
        with self.assertRaises(ValueError):
            self.examine("x + unknown")

    def test_bool_guard_and_boolean_result(self):
        self.provider.write_text("""module probe;
@id("probe.flag")
fn check_flag(flag: bool) -> bool
    requires flag
    ensures result == flag
{ flag }
""")
        report = m.audit(
            self.compiler, self.provider, self.work, self.clang, self.node, "probe.flag"
        )
        self.assertEqual(report["decision"], "agreed_return", report)
        self.assertEqual(
            [r["arguments"] for r in report["rows"]], [["true"], ["false"]]
        )
        self.assertEqual(
            report["rows"][0]["lanes"]["wasm"]["outcome"], {"returned": "1"}
        )

    def test_stale_source(self):
        observe = m.observe

        def drift(*a):
            result = observe(*a)
            self.provider.write_bytes(b"// changed\n")
            return result

        with patch.object(m, "observe", side_effect=drift):
            with self.assertRaisesRegex(ValueError, "drift"):
                self.examine("x + 1")
