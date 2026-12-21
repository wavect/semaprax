"""Contract edits must face both revisions' witnesses, even under a byte budget."""

from collections import Counter
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import boundary_delta as delta

encode = delta.review.encode


def result(kind, value="1"):
    return dict(
        kind=kind, evidence=dict(site=None, outcome=dict(kind=kind, value=value))
    )


class Comparison(unittest.TestCase):
    def test_transitions_and_verdict_order(self):
        for old, new, change in (
            ("ensures", "requires", "masked_failure"),
            ("runtime", "requires", "masked_failure"),
            ("returned", "requires", "lost_input"),
            ("requires", "requires", "rejected_both"),
            ("requires", "returned", "gained_input"),
            ("returned", "runtime", "new_failure"),
            ("requires", "ensures", "new_failure"),
            ("ensures", "runtime", "remaining_failure"),
            ("runtime", "returned", "repaired"),
            ("returned", "returned", "same_return"),
        ):
            self.assertEqual(delta.transition(result(old), result(new)), change)
        self.assertEqual(
            delta.transition(result("returned"), result("returned", "2")),
            "changed_result",
        )
        plans = [dict(obligations=2, planned=2)] * 2
        for counts, decision in (
            (Counter(repaired=2), "repaired"),
            (Counter(same_return=2), "preserved"),
            (Counter(repaired=1, rejected_both=1), "incomplete"),
            (Counter(repaired=1, lost_input=1), "lost_input"),
            (Counter(new_failure=1, masked_failure=1), "masked_failure"),
        ):
            self.assertEqual(delta.verdict(counts, plans), decision)
        for size in (0, 1):
            self.assertEqual(
                delta.verdict(Counter(repaired=1), [dict(obligations=size, planned=0)]),
                "incomplete",
            )

    def test_witness_union_and_deduplication(self):
        axes = [delta.pairs.m.Axis("i", "i64", 0, 100, ())]

        def entry(value):
            return dict(arguments=[dict(name="i", value=value)])

        inputs, plan = delta.selection(
            axes,
            dict(
                observation=dict(original=entry("73"), reduced=entry("100")),
                first_runtime=entry("14"),
            ),
            1,
            False,
        )
        self.assertEqual(
            inputs,
            {
                ("100",): ["boundary", "reduced"],
                ("73",): ["original"],
                ("14",): ["first_runtime"],
            },
        )
        self.assertEqual(plan, dict(cases=1, planned=1, obligations=4))

    def test_brief_fits_exactly_across_digit_boundaries(self):
        rows = [
            dict(
                arguments=[str(i)],
                change="repaired",
                before=result("runtime"),
                after=result("returned"),
            )
            for i in range(10)
        ]
        rows.append(
            dict(
                arguments=["11"],
                change="masked_failure",
                before=result("ensures"),
                after=result("requires"),
            )
        )
        rows.append(
            dict(
                arguments=["12"],
                change="same_return",
                before=result("returned"),
                after=result("returned"),
            )
        )
        report = dict(
            rows=rows,
            function="α😀",
            decision="masked_failure",
            before=dict(plan={}),
            after=dict(plan={}),
            cases=12,
            counts=Counter(r["change"] for r in rows),
        )
        wire = encode(report)
        full = json.loads(delta.brief(report, wire, 8192))
        self.assertEqual(full["evidence"], delta.review.digest(wire))
        self.assertEqual(
            [r["arguments"][0] for r in full["examples"]],
            ["11"] + [str(i) for i in range(10)],
        )
        for n in range(12):
            expected = encode(dict(full, examples=full["examples"][:n], omitted=11 - n))
            self.assertEqual(delta.brief(report, wire, len(expected)), expected)
            if n:
                self.assertEqual(
                    json.loads(delta.brief(report, wire, len(expected) - 1))["omitted"],
                    12 - n,
                )
            else:
                with self.assertRaises(ValueError):
                    delta.brief(report, wire, len(expected) - 1)

    def test_tool_drift_even_with_no_rows(self):
        with tempfile.TemporaryDirectory(
            dir=os.environ.get("SEMAPRAX_AUDIT_SCRATCH")
        ) as directory:
            work = Path(directory)
            path = work / "s.spx"
            path.write_bytes(b"fixture")
            prepared = (
                [],
                dict(observation={}, first_runtime=None),
                {"f": dict(return_type_id="i64")},
                "graph",
            )
            with (
                patch.object(
                    delta, "pins", side_effect=[{"compiler": "A"}, {"compiler": "B"}]
                ),
                patch.object(delta.pairs, "prepare", return_value=prepared),
                patch.object(
                    delta,
                    "selection",
                    return_value=({}, dict(obligations=0, planned=0, cases=0)),
                ),
                patch.object(Path, "read_bytes", return_value=b"fixture"),
            ):
                with self.assertRaisesRegex(ValueError, "drift"):
                    delta.audit(path, path, path, work, "f")


class Live(unittest.TestCase):
    def setUp(self):
        if not (os.environ.get("SPX") and os.environ.get("SEMAPRAX_AUDIT_SCRATCH")):
            self.skipTest("SPX and SEMAPRAX_AUDIT_SCRATCH required")
        directory = tempfile.TemporaryDirectory(
            dir=os.environ["SEMAPRAX_AUDIT_SCRATCH"]
        )
        self.addCleanup(directory.cleanup)
        self.work = Path(directory.name)
        self.old = self.work / "old.spx"
        self.new = self.work / "new.spx"
        self.source = (
            Path(__file__).resolve().parents[2]
            / "benchmarks/cross-language-v1/intent/wide.spx"
        ).read_bytes()
        self.old.write_bytes(self.source)
        self.new.write_bytes(self.source.replace(b"x <= 100", b"x <= 99"))

    def invoke(self, exit_code, *extra, budget=2):
        p = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                delta.__file__,
                "--compiler",
                os.environ["SPX"],
                "--scratch",
                self.work,
                "--before",
                self.old,
                "--after",
                self.new,
                "--function",
                "wide.edge",
                "--max-cases",
                str(budget),
                *extra,
            ],
            capture_output=True,
            timeout=90,
        )
        self.assertEqual(p.returncode, exit_code, p.stderr)
        if exit_code == 2:
            self.assertFalse(p.stdout)
            self.assertIn(b"refused", p.stderr)
            return p.stderr
        else:
            self.assertFalse(p.stderr)
        return p.stdout

    def test_three_way_repair_versus_excluding_the_failing_input(self):
        source = (
            Path(__file__).resolve().parents[2]
            / "benchmarks/cross-language-v1/intent/triple.spx"
        ).read_bytes()
        source = source.replace(b"triple.edge", b"wide.edge")
        self.old.write_bytes(source)
        self.new.write_bytes(source.replace(b"x + 1", b"x"))
        args = ("--strength", "3", "--strict")
        raw = self.invoke(0, *args, budget=16)
        repaired = json.loads(raw)
        self.assertEqual((repaired["decision"], repaired["strength"]), ("repaired", 3))
        self.assertEqual(repaired["before"]["plan"]["obligations"], 44)
        self.assertEqual(repaired["counts"]["repaired"], 1)
        receipt = self.work / "delta.json"
        receipt.write_bytes(raw)
        verify = ("--verify", str(receipt), "--max-bytes", "2048")
        short = self.invoke(0, *args, *verify, budget=16)
        self.assertLessEqual(len(short), 2048)
        self.assertEqual(json.loads(short)["strength"], 3)
        self.assertEqual(
            json.loads(short)["examples"][0]["arguments"], ["1", "true", "false"]
        )
        self.invoke(2, "--strength", "4", *verify, budget=16)
        self.new.write_bytes(source.replace(b"x >= 0", b"x >= 2"))
        masked = json.loads(self.invoke(1, *args, budget=16))
        self.assertEqual(masked["decision"], "masked_failure")
        self.assertEqual(masked["counts"]["masked_failure"], 1)
        self.assertGreater(masked["cases"], 16)

    def test_masking_and_full_replay(self):
        wire = self.invoke(1, "--strict")
        data = json.loads(wire)
        self.assertEqual(data["decision"], "masked_failure")
        self.assertEqual(data["cases"], 3)
        row = data["rows"][0]
        self.assertEqual(row["arguments"], ["100", "100"])
        self.assertEqual(row["origins"]["before"], ["boundary", "original", "reduced"])
        self.assertEqual(row["after"]["kind"], "requires")
        path = self.work / "receipt"
        path.write_bytes(wire)
        brief = self.invoke(0, "--verify", path, "--max-bytes", "1024")
        item = json.loads(brief)
        self.assertLessEqual(len(brief), 1024)
        self.assertEqual(item["evidence"], delta.review.digest(wire))
        self.assertEqual(item["examples"][0]["after"]["owner"], "wide.edge")
        for stale in (brief, wire + b" "):
            path.write_bytes(stale)
            self.invoke(2, "--verify", path, "--max-bytes", "1024")
        path.write_bytes(wire)
        self.new.write_bytes(self.new.read_bytes() + b"\n")
        self.invoke(2, "--verify", path)

    def test_weakening_alone_cannot_repair_the_body(self):
        self.new.write_bytes(self.source.replace(b"result == x", b"result >= x"))
        report = json.loads(self.invoke(1, "--strict", budget=16))
        self.assertEqual(report["decision"], "original_violation")
        self.assertEqual(report["counts"]["repaired"], 0)
        row = report["rows"][0]
        self.assertEqual(row["after"]["evidence"]["outcome"]["value"], "101")
        self.assertEqual(
            row["original_check"],
            dict(
                status="rejected",
                phase="ensures",
                index=0,
                clause=row["before"]["evidence"]["site"]["clause"],
            ),
        )

    def test_recursive_guard_failure_does_not_establish_entry_admission(self):
        old = b"""module bounds;
@id("wide.edge")
fn edge(x: bool) -> bool
    requires !x || edge(false)
    ensures result
{
    false
}
@id("app.main")
fn main() -> i64 { 0 }
"""
        self.old.write_bytes(old)
        self.new.write_bytes(
            old.replace(b"    requires !x || edge(false)\n", b"").replace(
                b"    false", b"    true"
            )
        )
        args = ("--strict", "--challenge-results=2")
        full = self.invoke(1, *args)
        report = json.loads(full)
        self.assertEqual(report["decision"], "unverified_repair")
        rows = {r["arguments"][0]: r for r in report["rows"]}
        self.assertEqual(rows["false"]["change"], "repaired")
        nested = rows["true"]
        site = nested["before"]["evidence"]["site"]
        self.assertEqual(site["function"], "wide.edge")
        self.assertEqual(site["arguments"][0]["value"], "false")
        self.assertEqual(nested["change"], "unverified_repair")
        self.assertEqual(nested["original_check"]["phase"], "requires")
        self.assertEqual(nested["original_check"]["status"], "inconclusive")
        self.assertEqual(report["challenges"]["shared_calls"], 1)
        path = self.work / "recursive-receipt"
        path.write_bytes(full)
        self.assertEqual(self.invoke(1, *args, "--verify", path), full)

    def test_repair_with_weakened_contract_and_replay(self):
        old = b"""module bounds;
@id("wide.edge")
fn edge(x: i64) -> i64
    requires x >= 0
    requires x <= 1
    ensures result == x
{
    if x == 1 { 2 } else { x }
}
@id("app.main")
fn main() -> i64 { 0 }
"""
        self.old.write_bytes(old)
        self.new.write_bytes(
            old.replace(b"result == x", b"result == x || x == 1").replace(
                b"if x == 1 { 2 } else { x }", b"x"
            )
        )
        args = ("--challenge-results=64", "--strict")
        full = self.invoke(1, *args, budget=2)
        report = json.loads(full)
        self.assertEqual(report["decision"], "weakened")
        self.assertTrue(report["counts"]["repaired"])
        self.assertTrue(report["counts"]["same_return"])
        self.assertTrue(report["challenges"]["counts"]["new_permission"])
        path = self.work / "repair-receipt"
        path.write_bytes(full)
        self.assertEqual(self.invoke(1, *args, "--verify", path, budget=2), full)

    def test_common_inputs_with_unchanged_results_and_replay(self):
        exact = b"""module bounds;
@id("wide.edge")
fn edge(x: i64) -> i64
    requires x >= 0
    requires x <= 3
    ensures result == x
{
    x
}
@id("app.main")
fn main() -> i64 { 0 }
"""
        self.old.write_bytes(exact)
        self.new.write_bytes(exact.replace(b"result == x", b"result >= x"))
        args = ("--challenge-results=22", "--strict")
        full = self.invoke(1, *args, budget=4)
        report = json.loads(full)
        self.assertEqual(report["decision"], "weakened")
        self.assertEqual(report["counts"]["same_return"], 4)
        self.assertEqual(report["challenges"]["counts"]["new_permission"], 8)
        path = self.work / "receipt"
        path.write_bytes(full)
        brief = self.invoke(1, *args, "--verify", path, "--max-bytes=1536", budget=4)
        self.assertEqual(json.loads(brief)["evidence"], delta.review.digest(full))
        self.assertEqual(json.loads(brief)["examples"][0]["change"], "new_permission")
        self.invoke(2, "--challenge-results=23", "--verify", path, budget=4)
        path.write_bytes(brief)
        self.invoke(2, *args, "--verify", path, budget=4)
        self.new.write_bytes(exact)
        incomplete = json.loads(
            self.invoke(1, "--challenge-results=4", "--strict", budget=4)
        )
        self.assertEqual(incomplete["decision"], "incomplete")
        self.assertEqual(incomplete["challenges"]["skipped"], 18)
        self.assertEqual(
            json.loads(self.invoke(0, *args, budget=4))["decision"], "preserved"
        )

    def test_real_repair_and_signature_drift(self):
        fixed = self.source.replace(
            b"if x == 100 && y == 100 { x + 1 } else { x }", b"x"
        )
        self.new.write_bytes(fixed)
        self.assertEqual(
            json.loads(self.invoke(0, "--strict", budget=16))["decision"], "repaired"
        )
        self.new.write_bytes(
            fixed.replace(b"y: i64", b"z: i64").replace(b"requires y", b"requires z")
        )
        self.assertIn(b"signature", self.invoke(2))

    def test_guided_only_and_runtime(self):
        self.old.write_bytes(
            self.source.replace(b"x == 100 && y == 100", b"x == 0 && y == 0")
        )
        self.new.write_bytes(
            self.source.replace(
                b"if x == 100 && y == 100 { x + 1 } else { x }", b"x / y"
            )
        )
        data = json.loads(self.invoke(1, "--strict", budget=1))
        row = next(r for r in data["rows"] if r["arguments"] == ["0", "0"])
        self.assertEqual(
            row["origins"],
            {"before": ["original", "reduced"], "after": ["first_runtime"]},
        )
        self.assertEqual(row["change"], "remaining_failure")
