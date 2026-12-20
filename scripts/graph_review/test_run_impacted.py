"""Impacted assertions: bounded eligibility and replay controls."""

import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import impact
import regression
import review
import run_impacted as runner

SPX = os.getenv("SPX")
HERE = Path(__file__).resolve().parent


def node(identity="check"):
    return dict(
        id=identity,
        persistent=True,
        params=[],
        ensures_graph=[{}],
        effects=[],
        return_type_id="i64",
        calls=[],
    )


class Controls(unittest.TestCase):
    def test_eligibility_and_outcomes(self):
        n = node()
        self.assertIsNone(runner.eligible({"check": n}, "check"))
        self.assertEqual(runner.eligible({}, "check"), "removed")
        for change in (
            dict(params=[{"type_id": "i64"}]),
            dict(ensures_graph=[]),
            dict(effects=["write"]),
            dict(persistent=False),
            dict(calls=["missing"]),
        ):
            self.assertEqual(
                runner.eligible({"check": dict(n, **change)}, "check"), "unsupported"
            )
        self.assertEqual(runner.classify(regression.POST), "postcondition_failed")
        self.assertEqual(runner.classify({"kind": "returned"}), "returned")
        self.assertEqual(runner.classify({"kind": "fuel_exhausted"}), "fuel_exhausted")
        self.assertEqual(
            runner.classify({"kind": "call_depth_exceeded"}), "call_depth_exceeded"
        )
        self.assertEqual(
            runner.classify({"kind": "failed", "status": {}}), "runtime_failed"
        )
        with self.assertRaises(ValueError):
            runner.classify({"kind": "unknown"})

    def test_stale_and_zero_selection(self):
        with tempfile.TemporaryDirectory() as work:
            p = Path(work)
            before, after, roots, receipt, compiler = [
                p / name for name in ("old", "new", "roots", "receipt", "compiler")
            ]
            for path, data in [
                (before, b"old"),
                (after, b"new"),
                (roots, b"[]"),
                (compiler, b"compiler"),
            ]:
                path.write_bytes(data)
            binary = review.digest(b"compiler")
            doc = {
                "compiler": binary,
                "before": {"source": review.digest(b"old")},
                "inventory": review.digest(b"[]"),
                "after": {"source": review.digest(b"new")},
                "roots": [],
            }
            full = review.encode(doc)
            receipt.write_bytes(b"wrong")
            with patch.object(impact, "generate", return_value=full):
                with self.assertRaises(ValueError):
                    runner.run(compiler, before, after, roots, receipt)
                receipt.write_bytes(full)
                wire, status = runner.run(compiler, before, after, roots, receipt)
            self.assertEqual(status, 4)
            self.assertEqual(json.loads(wire)["status"], "zero_selected")
            # A different snapshot could be read by the nested compilation
            # and restored before the runner rechecks its files.
            for change in (
                {"before": {"source": review.digest(b"other")}},
                {"inventory": review.digest(b"[ ]")},
            ):
                different = review.encode(dict(doc, **change))
                receipt.write_bytes(different)
                with patch.object(impact, "generate", return_value=different):
                    with self.assertRaisesRegex(ValueError, "identity drift"):
                        runner.run(compiler, before, after, roots, receipt)

    def test_selection_cap_never_executes(self):
        with tempfile.TemporaryDirectory() as work:
            p = Path(work)
            before, after, roots, receipt, compiler = [
                p / name for name in ("old", "new", "roots", "receipt", "compiler")
            ]
            for path, data in [
                (before, b"old"),
                (after, b"new"),
                (roots, b"[]"),
                (compiler, b"compiler"),
            ]:
                path.write_bytes(data)
            doc = {
                "compiler": review.digest(b"compiler"),
                "before": {"source": review.digest(b"old")},
                "inventory": review.digest(b"[]"),
                "after": {"source": review.digest(b"new")},
                "roots": [dict(id=str(i), selected=True) for i in range(17)],
            }
            full = review.encode(doc)
            receipt.write_bytes(full)
            with (
                patch.object(impact, "generate", return_value=full),
                patch.object(review, "compile_snapshot") as compile_graph,
            ):
                wire, status = runner.run(compiler, before, after, roots, receipt)
                compile_graph.assert_not_called()
            self.assertEqual(
                (status, json.loads(wire)["status"]), (4, "limit_exceeded")
            )

    def test_removed_unsupported_and_exhaustion_are_not_passes(self):
        with tempfile.TemporaryDirectory() as work:
            p = Path(work)
            before, after, roots, receipt, compiler = [
                p / name for name in ("old", "new", "roots", "receipt", "compiler")
            ]
            for path, data in [
                (before, b"old"),
                (after, b"new"),
                (roots, b"[]"),
                (compiler, b"compiler"),
            ]:
                path.write_bytes(data)
            binary = review.digest(b"compiler")
            graph = b"checked graph"
            doc = {
                "compiler": binary,
                "before": {"source": review.digest(b"old")},
                "inventory": review.digest(b"[]"),
                "after": {
                    "source": review.digest(b"new"),
                    "graph": review.digest(graph),
                    "revision": "rev",
                },
                "roots": [
                    dict(id="removed", selected=True),
                    dict(id="unsupported", selected=True),
                    dict(id="live", selected=True),
                ],
            }
            full = review.encode(doc)
            receipt.write_bytes(full)
            good = node("live")
            bad = dict(node("unsupported"), ensures_graph=[])
            info = {"graph": review.digest(graph), "revision": "rev"}
            outcome = {"kind": "fuel_exhausted"}
            with (
                patch.object(impact, "generate", return_value=full),
                patch.object(review, "compile_snapshot", return_value=(graph, binary)),
                patch.object(
                    impact,
                    "checked",
                    return_value=({}, {"live": good, "unsupported": bad}, ""),
                ),
                patch.object(regression, "checked", return_value=(info, good)),
                patch.object(
                    regression,
                    "evaluate",
                    return_value={"outcome": outcome, "interpreter": "digest"},
                ),
            ):
                wire, status = runner.run(compiler, before, after, roots, receipt)
            doc = json.loads(wire)
            self.assertEqual((status, doc["status"]), (4, "inconclusive"))
            self.assertEqual(
                [x["outcome"] for x in doc["cases"]],
                ["removed", "unsupported", "fuel_exhausted"],
            )

    def test_input_drift_during_evaluation_refuses(self):
        with tempfile.TemporaryDirectory() as work:
            p = Path(work)
            before, after, roots, receipt, compiler = [
                p / name for name in ("old", "new", "roots", "receipt", "compiler")
            ]
            for path, data in [
                (before, b"old"),
                (after, b"new"),
                (roots, b"[]"),
                (compiler, b"compiler"),
            ]:
                path.write_bytes(data)
            binary, graph = review.digest(b"compiler"), b"checked graph"
            doc = {
                "compiler": binary,
                "before": {"source": review.digest(b"old")},
                "inventory": review.digest(b"[]"),
                "after": {
                    "source": review.digest(b"new"),
                    "graph": review.digest(graph),
                    "revision": "rev",
                },
                "roots": [{"id": "live", "selected": True}],
            }
            full = review.encode(doc)
            receipt.write_bytes(full)
            good = node("live")

            def drift(*args):
                after.write_bytes(b"changed")
                return {"outcome": {"kind": "returned"}, "interpreter": "digest"}

            with (
                patch.object(impact, "generate", return_value=full),
                patch.object(review, "compile_snapshot", return_value=(graph, binary)),
                patch.object(impact, "checked", return_value=({}, {"live": good}, "")),
                patch.object(
                    regression,
                    "checked",
                    return_value=(
                        {"graph": review.digest(graph), "revision": "rev"},
                        good,
                    ),
                ),
                patch.object(regression, "evaluate", side_effect=drift),
            ):
                with self.assertRaises(ValueError):
                    runner.run(compiler, before, after, roots, receipt)


@unittest.skipUnless(SPX, "set SPX for live interpreter")
class Live(unittest.TestCase):
    def test_pass_failure_and_stale(self):
        source = b"""module impact_demo;
@id("demo.increment")
fn increment(x: i64) -> i64 { x + 1 }
@id("demo.check")
fn check() -> i64 ensures result == 2 { increment(1) }
@id("app.main")
fn main() -> i64 { 0 }
"""
        changed = source.replace(b"x + 1", b"x + 2")
        with tempfile.TemporaryDirectory() as work:
            p = Path(work)
            before, after, roots, receipt = [
                p / name for name in ("old.spx", "new.spx", "roots.json", "impact.json")
            ]
            before.write_bytes(source)
            after.write_bytes(source)
            roots.write_bytes(b'["demo.check"]\n')
            # Unchanged source correctly selects zero; use an unrelated prior
            # edit to exercise the successful assertion.
            before.write_bytes(source.replace(b"x + 1", b"x + 0"))
            receipt.write_bytes(impact.generate(Path(SPX), before, after, roots))
            wire, status = runner.run(Path(SPX), before, after, roots, receipt)
            self.assertEqual((status, json.loads(wire)["status"]), (0, "all_returned"))
            after.write_bytes(changed)
            with self.assertRaises(ValueError):
                runner.run(Path(SPX), before, after, roots, receipt)
            receipt.write_bytes(impact.generate(Path(SPX), before, after, roots))
            wire, status = runner.run(Path(SPX), before, after, roots, receipt)
            doc = json.loads(wire)
            self.assertEqual((status, doc["status"]), (3, "failed"))
            self.assertEqual(doc["cases"][0]["outcome"], "postcondition_failed")
