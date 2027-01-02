"""Check fold inventory drift, concrete executions and disagreement replay."""

import importlib.util
import os
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

HAS_SOLVER = importlib.util.find_spec("z3") is not None
if HAS_SOLVER:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import z3

    import operation_folds as folds

SPX = Path(os.environ.get("SPX", ""))


@unittest.skipUnless(HAS_SOLVER, "local z3-solver required")
class Inventory(unittest.TestCase):
    def test_current_encoders_are_complete(self):
        table = folds.check()
        self.assertEqual(table["problems"], [])
        self.assertEqual(sum(k.startswith("fold:") for k in table["supported"]), 12)

    def test_each_kind_of_row_is_required(self):
        for label, keep in (
            (
                "missing row fold:constant:increment:power2",
                lambda r: r.key != "fold:constant:increment:power2",
            ),
            (
                "missing row compare:<=:false",
                lambda r: r.key != "compare:<=:false",
            ),
            (
                "missing fault symbolic:requires",
                lambda r: (r.length, r.fault) != ("symbolic", "requires"),
            ),
            (
                "missing layout runtime=True swapped=True counter_first=False",
                lambda r: r.name != "symbolic-swapped",
            ),
        ):
            with self.subTest(label=label):
                rows = [r for r in folds.CASES if keep(r)]
                self.assertEqual(folds.check(rows)["problems"], [label])

    def test_newly_recognized_operator_needs_a_row(self):
        original = folds.fold_shape.binary

        def loose(node, op, ty="i64"):
            if op == "+" and node["op"] == "-":
                op = "-"
            return original(node, op, ty)

        with patch.object(folds.fold_shape, "binary", loose):
            self.assertEqual(folds.check()["problems"], ["missing row slot:sum:-"])

    def test_widened_domain_is_unreviewed(self):
        with patch.object(folds.fold_contracts, "_domain", lambda node, proof: True):
            self.assertEqual(
                folds.check()["problems"],
                [
                    "unreviewed shape long-runtime",
                    "unreviewed shape high-seed",
                    "unreviewed shape negative-seed",
                ],
            )

    def test_changed_encoder_source_needs_review(self):
        current = folds.sources()
        for module, before, after, problem in (
            (
                "fold_contracts",
                "z3.ZeroExt(64, seed)",
                "z3.SignExt(64, seed)",
                "review operation fold_contracts:z3.SignExt",
            ),
            (
                "fold_contracts",
                "modulus > 1 << 32",
                "modulus > 1 << 33",
                "review changed encoder fold_contracts.runtime_proof",
            ),
            (
                "fold_math",
                "def step(",
                "def extra():\n    pass\n\n\ndef step(",
                "review changed encoder fold_math.extra",
            ),
        ):
            with self.subTest(problem=problem):
                self.assertIn(before, current[module])
                changed = {module: current[module].replace(before, after)}
                self.assertIn(problem, folds.drift(changed))

    def test_out_of_range_count_cannot_become_a_long_replay(self):
        row = folds.BY_NAME["symbolic-steps-high"]
        self.assertTrue(folds.bounded(row, (row.seed, row.steps)))
        self.assertFalse(folds.bounded(row, (row.seed, row.steps - 1)))
        self.assertTrue(folds.bounded(row, (0, 0)))

    def test_reference_results_are_pinned(self):
        # Worked by hand from the source loop.
        for name, value in (
            ("literal-counter-power2-short", (17 * 31 + 1) * 31),
            ("literal-increment-power2-short", (17 * 31 + 17) * 31 + 17),
            ("literal-sum-limit", 0),
            ("symbolic-zero-increment", 5),
            ("compare-lt-open", 0),
        ):
            self.assertEqual(
                folds.BY_NAME[name].expected, dict(kind="returned", value=value)
            )


@unittest.skipUnless(
    HAS_SOLVER and SPX.is_absolute(), "local compiler and z3-solver required"
)
class Live(unittest.TestCase):
    def control(self, checker, name, attribute, wrong):
        with patch.object(folds.fold_contracts, attribute, wrong):
            report = folds.run(checker, [name])
            self.assertEqual(report["status"], "disagreement", report["rows"])
            self.assertEqual(folds.replay(checker, report)["status"], "disagreement")
        (row,) = report["rows"]
        self.assertEqual(row["differences"], ["solver.value"])
        self.assertEqual(len(report["disagreements"]), 1)
        self.assertEqual(folds.replay(checker, report)["status"], "agreed")
        return report["disagreements"][0]

    def test_truncated_literal_summary_has_replay(self):
        def truncated(seed, proof):
            scale, offset, modulus = (
                int(proof[k]) for k in ("scale", "offset", "modulus")
            )
            return z3.URem(seed * scale + offset, modulus)

        item = self.control(
            folds.ops.Checker(SPX), "literal-wide", "residue", truncated
        )
        self.assertIn("while count > 0", item["source"])

    def test_extra_runtime_step_is_reduced(self):
        original = folds.fold_contracts.runtime_residue

        def extra(seed, steps, proof):
            return original(seed, steps + 1, proof)

        item = self.control(
            folds.ops.Checker(SPX),
            "symbolic-increment-modulo-short",
            "runtime_residue",
            extra,
        )
        self.assertEqual((item["seed"], item["steps"]), (0, 0))

    def test_recorded_source_cannot_be_replaced(self):
        row = folds.BY_NAME["literal-wide"]
        item = dict(
            name=row.name,
            target="interpreter",
            seed=row.seed,
            steps=row.steps,
            source="module other;\n",
        )
        with self.assertRaisesRegex(ValueError, "recorded source drift"):
            folds.replay(
                folds.ops.Checker(SPX),
                dict(schema=folds.SCHEMA, disagreements=[item]),
            )

    def test_folds_agree(self):
        hosts = {
            lane: Path(os.environ[var])
            for lane, var in (("native", "CLANG"), ("wasm", "NODE"))
            if os.environ.get(var)
        }
        report = folds.run(folds.ops.Checker(SPX, hosts=hosts))
        errors = [r for r in report["rows"] if r["status"] != "agreed"]
        self.assertEqual(report["inventory"]["problems"], [])
        self.assertEqual(report["status"], "agreed", errors[:8])
        self.assertEqual(
            report["totals"]["agreed"],
            len(folds.CASES) + len(folds.REPRESENTATIVES) * len(hosts),
        )
        print(
            len(report["coverage"]),
            "signatures,",
            len(folds.CASES),
            "checked rows,",
            report["totals"]["agreed"],
            "agreements",
        )


if __name__ == "__main__":
    unittest.main()
