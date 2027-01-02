"""Check variant inventory drift, concrete executions and disagreement replay."""

from dataclasses import replace
import importlib.util
import os
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

HAS_SOLVER = importlib.util.find_spec("z3") is not None
if HAS_SOLVER:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import operation_variants as variants

SPX = Path(os.environ.get("SPX", ""))


@unittest.skipUnless(HAS_SOLVER, "local z3-solver required")
class Inventory(unittest.TestCase):
    def test_every_accepted_operation_has_rows(self):
        table = variants.check()
        self.assertEqual(table["problems"], [])
        refused = {key for keys in table["unsupported"].values() for key in keys}
        self.assertLessEqual(
            {
                "payload:i32",
                "payload:string",
                "construct:match",
                "pattern:literal_pattern",
            },
            refused,
        )

    def test_return_and_failure_each_need_a_row(self):
        rows = [r for r in variants.CASES if r.key != "pattern:or_pattern"]
        self.assertEqual(
            variants.check(rows)["problems"], ["missing row pattern:or_pattern"]
        )
        rows = [
            r for r in variants.CASES if r.key != "arm:guard" or type(r.expected) is int
        ]
        self.assertEqual(
            variants.check(rows)["problems"], ["missing failure arm:guard"]
        )

    def test_unreviewed_encoder_operations(self):
        text = variants.source_text()
        for addition, problem in (
            ('def f(e):\n    return e["kind"] == "cast"\n', "unreviewed kind cast"),
            ('def f(op):\n    return op == "%"\n', "unreviewed operators %"),
            ('CLAUSES = ("invariant_graph",)\n', "missing row clause:invariant_graph"),
        ):
            with self.subTest(problem=problem):
                table = variants.check(text=text + "\n" + addition)
                self.assertEqual(
                    table["problems"], [problem, "review changed encoder variant_terms"]
                )
        with patch.object(variants.terms, "SCALARS", ("bool", "i64", "i32")):
            self.assertEqual(variants.check()["problems"], ["missing row payload:i32"])

    def test_encoder_drift_without_a_new_kind(self):
        changed = variants.source_text().replace("yes, no", "no, yes", 1)
        self.assertNotEqual(changed, variants.source_text())
        self.assertEqual(
            variants.check(text=changed)["problems"],
            ["review changed encoder variant_terms"],
        )

    def test_replay_rejects_changed_source_before_execution(self):
        row = variants.CASES[0]
        item = dict(
            name=row.name,
            args=list(row.args),
            target="interpreter",
            status="disagreement",
            source="module other;\n",
        )
        report = dict(schema=variants.SCHEMA, rows=[item])
        with self.assertRaisesRegex(ValueError, "recorded source drift"):
            variants.replay(None, report)
        item["args"] = [True, 1]
        with self.assertRaisesRegex(ValueError, "invalid recorded values"):
            variants.replay(None, report)


@unittest.skipUnless(
    HAS_SOLVER and SPX.is_absolute(), "local compiler and z3-solver required"
)
class Live(unittest.TestCase):
    def setUp(self):
        self.checker = variants.ops.Checker(SPX)

    def disagreement(self, name):
        report = variants.run(self.checker, [name])
        self.assertEqual(report["status"], "disagreement", report["rows"])
        (row,) = report["rows"]
        return report, row

    def test_swapped_selection_is_minimized_and_replayed(self):
        choose = variants.terms.choose
        with patch.object(
            variants.terms, "choose", lambda test, yes, no: choose(test, no, yes)
        ):
            report, row = self.disagreement("number-0")
            self.assertEqual(
                variants.replay(self.checker, report)["status"], "disagreement"
            )
        self.assertEqual(row["original_args"], [variants.LO, False])
        self.assertEqual(row["args"], [1, False])
        self.assertIn("(1, false)", row["source"])
        # The same recorded input agrees once the encoding is restored.
        self.assertEqual(variants.replay(self.checker, report)["status"], "agreed")

    def test_dropped_alternative_disagrees(self):
        accepted = variants.terms.pattern_cases

        def wrong(pattern, layout):
            cases = accepted(pattern, layout)
            return cases[:1] if pattern["kind"] == "or_pattern" else cases

        with patch.object(variants.terms, "pattern_cases", wrong):
            _, row = self.disagreement("grouped-1")
        self.assertEqual(row["solver"]["value"], 2)
        self.assertEqual(row["actual"]["value"], 1)

    def test_discarded_payload_failure_cannot_be_dropped(self):
        # Without a staged let, an unread payload would never be evaluated.
        with patch.object(variants.terms.Lower, "bind", lambda self, value, out: value):
            _, row = self.disagreement("discarded-0")
        self.assertEqual(row["solver"]["kind"], "returned")
        self.assertEqual(row["actual"]["status"]["code"], 4)

    def test_fixed_observation_is_independent_of_the_engines(self):
        row = next(r for r in variants.CASES if r.name == "flag-0")
        (report,) = variants.execute(self.checker, [replace(row, expected=12)])
        self.assertEqual(report["status"], "disagreement", report)
        self.assertEqual(report["differences"], ["fixed.interpreter"])

    def test_variant_operations(self):
        hosts = {
            lane: Path(os.environ[name])
            for lane, name in (("native", "CLANG"), ("wasm", "NODE"))
            if os.environ.get(name)
        }
        report = variants.run(variants.ops.Checker(SPX, hosts=hosts))
        errors = [
            {k: v for k, v in r.items() if k != "source"}
            for r in report["rows"]
            if r["status"] != "agreed"
        ]
        self.assertEqual(errors[:8], [])
        self.assertEqual(report["inventory"]["problems"], [])
        self.assertEqual(report["unreached_branches"], [])
        self.assertEqual(
            {r["name"]: r["status"] for r in report["refused"]},
            {r.name: "unsupported" for r in variants.REFUSED},
            report["refused"],
        )
        self.assertEqual(report["status"], "agreed")
        self.assertEqual(
            report["totals"]["agreed"],
            len(variants.CASES) + len(variants.REPRESENTATIVES) * len(hosts),
        )
        print(
            len(report["coverage"]),
            "operations,",
            len(variants.CASES),
            "checked rows,",
            report["totals"]["agreed"],
            "agreements",
        )


if __name__ == "__main__":
    unittest.main()
