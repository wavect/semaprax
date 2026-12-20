"""Contract review must account for unsupported rows as well as proven breaks."""

import copy
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import against
import review
from test_api_diff import node
from test_strength import boolean


def inventory(*names):
    return {name: dict(node(name), result_id="r") for name in names}


class Review(unittest.TestCase):
    def compare(self, old, new, unique=False):
        return against.compare(old, new, False, unique)

    def test_short_witness_keeps_boolean_identity_and_integer_order(self):
        original = dict(args=[-90, -80, False, 1, 80, True, 80], results=[-50, 90])
        small = against.short_witness(original, [-100, -50, 1, 100])
        self.assertEqual(
            small, dict(args=[-52, -51, False, 1, 2, True, 2], results=[-50, 3])
        )
        self.assertIs(small["args"][2], False)
        self.assertIs(small["args"][5], True)
        self.assertEqual(
            against.short_witness(dict(args=[4, -2], result=5), [-6, 0, 6]),
            dict(args=[1, -1], result=2),
        )

    def test_real_endpoint_literal_remains_pinned(self):
        hi = against.order.HI
        bound = dict(kind="int", type_id="i64", ownership_mode="value", value=str(hi))
        clause = dict(boolean(True), kind="binary", op="==", left=bound, right=bound)
        model = against.strength.Model(
            dict(node("x", requires=[clause]), result_id="r")
        )
        self.assertIn(hi, model.literals)
        self.assertIn(against.order.LO, model.constants)
        self.assertEqual(
            against.short_witness(
                dict(args=[hi, against.order.LO]), against.anchors(model)
            ),
            dict(args=[hi, 0]),
        )

    def test_inventory_and_signature(self):
        old = inventory("a", "b", "z")
        new = inventory("a", "b", "c")
        new["a"]["name"] = "renamed"
        new["b"]["params"][0]["type_id"] = "bool"
        rows = self.compare(old, new)["rows"]
        self.assertEqual([x["id"] for x in rows], ["a", "b", "c", "z"])
        self.assertEqual(
            [x["breaks"] for x in rows],
            [["renamed_function"], ["changed_signature"], [], ["removed_function"]],
        )
        self.assertEqual(rows[2]["kind"], "added")
        self.assertIsNone(rows[3]["comparison"])
        new = copy.deepcopy(old)
        new["a"]["params"][0]["name"] = "another"
        self.assertEqual(self.compare(old, new)["status"], "compatible")
        new["a"]["params"][0]["ownership_mode"] = "borrow"
        self.assertIn("changed_signature", self.compare(old, new)["rows"][0]["breaks"])

    def test_effects_and_unsupported_combined(self):
        old = inventory("f", "g")
        new = inventory("f", "g")
        new["f"]["effects"] = ["clock.read"]
        new["g"]["ensures_graph"] = [dict(boolean(True), kind="call")]
        report = self.compare(old, new)
        self.assertEqual(report["status"], "breaking")
        first, second = report["rows"]
        self.assertEqual(first["effects_added"], ["clock.read"])
        self.assertIn("expanded_effects", first["breaks"])
        self.assertIn("after_unsupported", first["incomplete"])
        self.assertEqual(second["status"], "inconclusive")
        reverse = self.compare(new, old)
        self.assertEqual(reverse["status"], "inconclusive")
        self.assertEqual(reverse["rows"][0]["effects_removed"], ["clock.read"])

    def test_empty_infeasible_and_ambiguous(self):
        old, new = inventory("a", "b"), inventory("a", "b")
        new["a"]["requires_graph"] = [boolean(False)]
        new["b"]["ensures_graph"] = [boolean(False)]
        report = self.compare(old, new)
        self.assertEqual(report["status"], "inconclusive")
        self.assertEqual(
            [r["strength_after"]["status"] for r in report["rows"]],
            ["empty_domain", "infeasible"],
        )
        self.assertEqual(self.compare(old, old)["status"], "compatible")
        strict = self.compare(old, old, True)
        self.assertEqual(strict["status"], "breaking")
        for r in strict["rows"]:
            self.assertIn("multiple_results", r["breaks"])
            pair = r["strength_after"]["witnesses"]["ambiguous"]["results"]
            self.assertNotEqual(*pair)

    def test_limits_and_metadata(self):
        one = inventory("one")
        self.assertEqual(
            against.compare(one, one, True, False)["status"], "inconclusive"
        )
        with (
            patch.object(against, "MAX_WORK", 0),
            patch.object(against.strength, "analyze", side_effect=AssertionError),
        ):
            result = self.compare(one, one)
            self.assertEqual(result["status"], "inconclusive")
            self.assertEqual(result["work_upper"], 0)
        with self.assertRaises(ValueError):
            self.compare({}, {})
        with self.assertRaises(ValueError):
            self.compare(one, inventory(*(str(i) for i in range(against.MAX_IDS))))

    def test_compact_keeps_witnesses_and_replay_is_exact(self):
        old = inventory("x")
        doc = self.compare(old, old, True)
        full = against.render(doc, False, review.MAX_REPORT)
        short = against.render(doc, True, review.MAX_REPORT, full)
        out = json.loads(short)
        self.assertEqual(out["receipt"], review.digest(full))
        self.assertEqual(out["rows"][0][-2], "=")
        self.assertEqual(
            out["rows"][0][-1][2]["ambiguous"],
            doc["rows"][0]["strength_after"]["witnesses"]["ambiguous"],
        )
        self.assertEqual(against.render(doc, True, len(short)), short)
        with self.assertRaises(ValueError):
            against.render(doc, True, len(short) - 1)
        for data in (short, full + b" ", full.replace(b"breaking", b"compatible")):
            with self.assertRaisesRegex(ValueError, "stale"):
                against.render(doc, True, review.MAX_REPORT, data)


SOURCE = b"""module demo;
@id("demo.choose") fn choose(x:i64)->i64 requires true ensures result == x { x }
@id("demo.main") fn main()->i64 ensures result == 0 { 0 }
"""


@unittest.skipUnless(os.environ.get("SPX"), "set SPX for checked graph")
class Live(unittest.TestCase):
    def setUp(self):
        root = tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR"))
        self.addCleanup(root.cleanup)
        self.root = Path(root.name)
        self.compiler = Path(os.environ["SPX"])
        self.left = self.root / "old.spx"
        self.right = self.root / "new.spx"
        self.left.write_bytes(SOURCE)
        self.right.write_bytes(
            SOURCE.replace(b"ensures result == x", b"ensures true").replace(
                b"{ x }", b"{ 0 }"
            )
        )

    def test_cli_witness_replay_and_refusal(self):
        def run(*extra):
            return subprocess.run(
                [
                    sys.executable,
                    "-I",
                    "-B",
                    against.__file__,
                    "--compiler",
                    self.compiler,
                    "--before",
                    self.left,
                    "--after",
                    self.right,
                    *extra,
                ],
                capture_output=True,
                timeout=90,
            )

        result = run()
        self.assertEqual(result.returncode, 3, result.stderr)
        receipt = self.root / "receipt"
        receipt.write_bytes(result.stdout)
        rows = json.loads(result.stdout)["rows"]
        self.assertEqual([r["id"] for r in rows], ["demo.choose", "demo.main"])
        witness = rows[0]["comparison"]["witnesses"]["added_result"]
        self.assertNotEqual(witness["args"][0], witness["result"])
        self.assertEqual(witness, dict(args=[0], result=1))
        short = run("--verify", receipt, "--compact")
        self.assertEqual(short.returncode, 3, short.stderr)
        self.assertEqual(
            json.loads(short.stdout)["receipt"], review.digest(result.stdout)
        )
        small = run("--max-bytes", "8")
        self.assertEqual((small.returncode, small.stdout), (1, b""))
        self.right.write_bytes(self.right.read_bytes() + b"\n")
        stale = run("--verify", receipt)
        self.assertEqual((stale.returncode, stale.stdout), (1, b""))
        self.assertIn(b"stale receipt", stale.stderr)

    def test_narrowed_input_and_unsupported_formula(self):
        for clause, expected in [
            (b"x == 0", "breaking"),
            (b"x + 1 > 0", "inconclusive"),
        ]:
            self.right.write_bytes(
                SOURCE.replace(b"requires true", b"requires " + clause)
            )
            doc = against.generate(self.compiler, self.left, self.right)
            self.assertEqual(doc["status"], expected)
            if expected == "breaking":
                self.assertNotEqual(
                    doc["rows"][0]["comparison"]["witnesses"]["removed_input"]["args"][
                        0
                    ],
                    0,
                )

    def test_live_declaration_and_effect_changes(self):
        # The added capability is declared in source. Neither snapshot is run.
        self.right.write_bytes(
            SOURCE.replace(
                b"module demo;", b"module demo;\npermit { fs.read }"
            ).replace(b"choose(x:i64)->i64", b"pick(x:i64)->i64 uses { fs.read }")
        )
        doc = against.generate(self.compiler, self.left, self.right)
        self.assertEqual(doc["status"], "breaking")
        row = doc["rows"][0]
        self.assertEqual(row["effects_added"], ["fs.read"])
        self.assertIn("expanded_effects", row["breaks"])
        self.assertIn("renamed_function", row["breaks"])
        self.assertIn("after_unsupported", row["incomplete"])
        self.assertIn("module_metadata_changed", doc["incomplete"])

    def test_disconnected_declaration_cannot_hide(self):
        self.right.write_bytes(
            SOURCE.replace(b'@id("demo.choose")', b'@id("demo.replacement")')
        )
        doc = against.generate(self.compiler, self.left, self.right)
        self.assertEqual(doc["status"], "breaking")
        self.assertEqual(
            [(r["id"], r["kind"]) for r in doc["rows"]],
            [
                ("demo.choose", "removed"),
                ("demo.main", "matched"),
                ("demo.replacement", "added"),
            ],
        )

    def test_source_drift(self):
        original = against.compare

        def drift(*args):
            result = original(*args)
            self.left.write_bytes(SOURCE + b" ")
            return result

        with (
            patch.object(against, "compare", side_effect=drift),
            self.assertRaisesRegex(ValueError, "source drift"),
        ):
            against.generate(self.compiler, self.left, self.right)


if __name__ == "__main__":
    unittest.main()
