"""Fixed-specification controls for scalar alternatives and live replay."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import behavior_batch as b
from test_prove_live import SPX, Z3, source


def fixture():
    old = {"a": {"body": 0, "ensures": True}, "z": {"body": 1}}
    new = {"a": {"body": 1, "ensures": True}, "z": {"body": 2}}
    rows = [dict(id=k, status="proved") for k in old]
    base = dict(other="other", revision="base", rows=rows)
    doc = dict(before=base, after=dict(base, revision="edit"), status="clear")
    return doc, old, new


class DecisionTests(unittest.TestCase):
    def test_cleanup_changes_require_a_changed_body_and_no_ownership_work(self):
        plan = dict(
            schema="semaprax.cleanup-plan.v2",
            slots=[],
            entry_state=dict(live_owned_parameters=[]),
            exits=[dict(finalize_in_order=[])],
        )
        left = {"f": dict(body=0, cleanup=plan)}
        arithmetic = dict(plan, status_sources=["overflow"])
        right = {"f": dict(body=1, cleanup=arithmetic)}
        self.assertEqual(b.changes(left, right), ([], ["f"]))
        self.assertIn("cleanup", right["f"])
        self.assertEqual(
            b.changes(left, {"f": dict(body=0, cleanup=arithmetic)}), (["f"], [])
        )
        for changed in (
            dict(plan, slots=[0]),
            dict(plan, entry_state=dict(live_owned_parameters=[0])),
            dict(plan, exits=[dict(finalize_in_order=[0])]),
            dict(plan, schema="future"),
        ):
            other = {"f": dict(body=1, cleanup=changed)}
            self.assertEqual(b.changes(left, other), (["f"], ["f"]))
            self.assertEqual(b.changes(other, left), (["f"], ["f"]))

    def test_inventory_and_specification(self):
        doc, old, new = fixture()
        changed = dict(new, a={"body": 1, "ensures": 1}, other={"body": 3})
        del changed["z"]
        self.assertEqual(b.changes(old, changed), (["a", "other", "z"], ["a"]))
        with patch.object(b.behavior_preview, "symbolic", side_effect=AssertionError):
            result = b.assess(None, None, doc, old, changed)
            self.assertEqual((result["status"], result["id"]), ("review", "a"))
            doc["after"]["other"] = "different"
            result = b.assess(None, None, doc, old, new)
            self.assertEqual(result["status"], "review")
            self.assertTrue(result["metadata_changed"])

    def test_module_only_review_has_compact_reason(self):
        doc, old, _ = fixture()
        doc["after"]["other"] = "different"
        doc.update(status="review", contracts=dict(rows=[]))
        result = b.assess(None, None, doc, old, old)
        report = dict(
            decisions=[b.preview_edit.EXIT[result["status"]]],
            reasons=[result["id"]],
            reason_kinds=[result["reason"]],
        )
        code, wire = b.render(report, True)
        self.assertEqual(code, 4)
        self.assertEqual(json.loads(wire)["reasons"], [None])
        self.assertEqual(json.loads(wire)["reason_kinds"], ["module_metadata"])

    def test_every_body_and_refutation_precedence(self):
        doc, old, new = fixture()
        difference = dict(status="difference", predicted=["1", "2"], arguments=[])
        with (
            patch.object(
                b.behavior_preview,
                "symbolic",
                side_effect=[dict(status="unknown"), difference],
            ),
            patch.object(b, "replay", return_value=[{}, {}]) as evaluate,
        ):
            result = b.assess(None, None, doc, old, new)
        self.assertEqual((result["status"], result["id"]), ("refuted", "z"))
        self.assertEqual(list(result["comparisons"]), ["a", "z"])
        self.assertEqual(evaluate.call_count, 1)

    def test_unknown_unsupported_and_disjoint_do_not_clear(self):
        doc, old, new = fixture()
        for state in ("unknown", "disjoint", "unsupported"):
            with patch.object(
                b.behavior_preview, "symbolic", return_value={"status": state}
            ):
                result = b.assess(None, None, doc, old, new)
            self.assertEqual((result["status"], result["id"]), ("review", "a"))

    def test_interpreter_disagreement_refuses(self):
        diff = dict(predicted=["0", "1"], arguments=["42"])
        same = dict(outcome=dict(kind="returned", value="0"))
        with (
            patch.object(b.regression, "evaluate", return_value=same),
            self.assertRaisesRegex(ValueError, "did not replay"),
        ):
            b.replay(None, (b"one", b"two"), ("one", "two"), ({}, {}), diff)

    def test_byte_budget_stale_and_compact(self):
        report = dict(
            decisions=[0, 4], reasons=[None, "f"], reason_kinds=["none", "unknown"]
        )
        raw = b.review.encode(report)
        code, wire = b.render(report, True, prior=raw)
        self.assertEqual(code, 4)
        self.assertEqual(b.render(report, True, len(wire)), (code, wire))
        for size in (True, len(wire) - 1, b.review.MAX_REPORT + 1):
            with self.assertRaises(ValueError):
                b.render(report, True, size)
        for previous in (raw + b" ", wire):
            with self.assertRaises(ValueError):
                b.render(report, prior=previous)


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and Z3, "set SPX and install z3-solver"
)
class LiveBatch(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name).resolve()
        self.before = self.write("base", "0")

    def write(self, name, body, ensures="result >= 0"):
        path = self.work / (name + ".spx")
        path.write_text(
            source(requires=("x == 1234567",), ensures=(ensures,), body=body)
        )
        return path

    def test_disconnected_helper_alternatives_and_cold(self):
        different = self.write("wrong", "1")
        equal = self.write("equal", "0 + 0")
        paths = [equal, different, different]
        original = [p.read_bytes() for p in (self.before, *paths)]
        cmd = [
            sys.executable,
            "-I",
            "-B",
            b.__file__,
            "--before",
            self.before,
            "--compiler",
            SPX,
            "--scratch",
            self.work,
        ]
        for path in paths:
            cmd.extend(["--after", path])
        first = subprocess.run(cmd, capture_output=True, timeout=120)
        self.assertEqual(first.returncode, 3, first.stderr)
        doc = json.loads(first.stdout)
        self.assertEqual([r[2] for r in doc["batch"]["rows"]], [0, 0, 0])
        self.assertEqual(doc["decisions"], [0, 3, 3])
        self.assertEqual(doc["reasons"], [None, "rates.rate", "rates.rate"])
        clear, refuted = doc["assessments"]
        self.assertEqual(
            clear["comparisons"]["rates.rate"]["status"], "no_difference_found"
        )
        evidence = refuted["comparisons"]["rates.rate"]
        self.assertEqual(evidence["arguments"], ["1234567"])
        self.assertEqual(
            [v["outcome"]["value"] for v in evidence["observations"]], ["0", "1"]
        )
        prior = self.work / "receipt.json"
        prior.write_bytes(first.stdout)
        with (
            patch.object(
                b.batch.ps.Session, "preview_batch", side_effect=AssertionError
            ),
            patch.object(
                b.preview_edit, "generate", wraps=b.preview_edit.generate
            ) as cold,
        ):
            code, wire = b.run(Path(SPX), self.before, paths, self.work, prior, True)
        self.assertEqual(cold.call_count, 3)
        brief = json.loads(wire)
        self.assertEqual((code, brief["decisions"]), (3, [0, 3, 3]))
        self.assertEqual(brief["full"], b.review.digest(first.stdout))
        self.assertEqual(brief["reasons"], doc["reasons"])
        self.assertEqual(brief["reason_kinds"], ["none", "difference", "difference"])
        doc["decisions"][1] = 0
        prior.write_bytes(b.review.encode(doc))
        stale = subprocess.run(
            cmd + ["--verify", prior], capture_output=True, timeout=120
        )
        self.assertEqual((stale.returncode, stale.stdout), (2, b""))
        self.assertEqual(original, [p.read_bytes() for p in (self.before, *paths)])

    def test_compatible_strengthening_and_invalid_body(self):
        stronger = self.work / "stronger.spx"
        stronger.write_text(
            source(requires=("x == 1234567",), ensures=("result >= 0", "result == 0"))
        )
        wrong = self.write("bad", "-1")
        code, raw = b.run(
            Path(SPX), self.before, [self.before, stronger, wrong], self.work
        )
        doc = json.loads(raw)
        self.assertEqual((code, doc["decisions"]), (3, [0, 4, 3]))
        self.assertEqual(doc["batch"]["rows"][1][2], 0)
        self.assertEqual(doc["assessments"][1]["specification"], ["rates.rate"])
        self.assertEqual(doc["assessments"][2]["reason"], "preview")

    def test_drift_after_evaluation_discards_all_results(self):
        changed = self.write("changed", "1")
        original = b.replay

        def drift(*a, **kw):
            result = original(*a, **kw)
            changed.write_bytes(changed.read_bytes() + b"\n")
            return result

        with (
            patch.object(b, "replay", side_effect=drift),
            self.assertRaisesRegex(ValueError, "inputs or tools changed"),
        ):
            b.run(Path(SPX), self.before, [changed], self.work)
