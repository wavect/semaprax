"""Focused gate of the record reduction benchmark. SEMAPRAX names a built
compiler; SEMAPRAX_RECORD_TARGETS is a comma-separated list, `native` by default."""
import importlib.util
import json
import os
import tempfile
import unittest
from pathlib import Path

# Loaded by path: the sibling benchmark also has a module named `measure`.
_spec = importlib.util.spec_from_file_location(
    "record_measure", Path(__file__).resolve().parent / "measure.py")
measure = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(measure)


def split(variant):
    """The text before, inside and after the kernel of one program."""
    before, rest = measure.SOURCES[variant].read_text().split("// kernel begins\n")
    kernel, after = rest.split("// kernel ends\n")
    return before, kernel, after


def row_order(scenario, count):
    """A naive fused loop, which adds each amount before the next transform."""
    total = 0
    try:
        for row in measure.orders(scenario, count):
            total = measure.checked(total + measure.charge(*row), measure.ADD)
    except measure.matrix.Overflow as failure:
        return str(failure)
    return total


class Oracle(unittest.TestCase):
    def test_programs_differ_only_in_their_kernel(self):
        parts = {variant: split(variant) for variant in measure.VARIANTS}
        self.assertEqual(len({(before, after) for before, _, after in parts.values()}), 1)
        self.assertEqual(len({kernel for _, kernel, _ in parts.values()}), 3)
        self.assertIn("vec_with_capacity", parts["staged"][1])
        for variant in ("fused", "loop"):
            self.assertNotIn("vec_with_capacity", parts[variant][1])
            self.assertNotIn("vec_push", parts[variant][1])

    def test_controls_select_both_failures(self):
        answers = {name: measure.expected(*control) for name, control in measure.CONTROLS.items()}
        self.assertEqual(answers["empty"], (0, 0))
        self.assertEqual(answers["short-circuit"], (0, 0))
        self.assertEqual(answers["sum-overflow"], measure.ADD)
        self.assertEqual(answers["late-transform-overflow"], measure.MUL)

    def test_a_naive_fusion_would_select_the_other_failure(self):
        control = measure.CONTROLS["late-transform-overflow"]
        self.assertEqual(row_order(*control), measure.ADD)
        self.assertNotEqual(row_order(*control), measure.expected(*control))

    def test_generated_rows_reach_every_branch(self):
        rows = measure.orders(*measure.CONTROLS["generated"])
        self.assertEqual({kind for kind, _, _ in rows}, {0, 1, 2})
        bulk = {quantity for kind, quantity, _ in rows if kind == 1}
        self.assertTrue(0 in bulk and bulk & {1, 2} and bulk & set(range(3, 8)), bulk)

    def test_bulk_negative_division_truncates_toward_zero(self):
        self.assertEqual(measure.charge(1, 3, -7), -19)
        self.assertEqual(measure.charge(1, 3, 7), 19)

    def test_wrong_results_are_refused(self):
        row = {"exit": 0, "stdout": "8 2", "stdout_empty": False, "stderr": ""}
        measure.verify("native", "x", (8, 2), row)
        for answer in ((9, 2), (8, 1), measure.ADD):
            with self.assertRaises(SystemExit):
                measure.verify("native", "x", answer, row)
        failed = {"exit": 1, "stdout": "", "stdout_empty": True, "stderr": "semaprax.arithmetic.v1/1"}
        measure.verify("wasm", "x", measure.ADD, failed)
        with self.assertRaises(SystemExit):
            measure.verify("wasm", "x", measure.MUL, failed)


class Programs(unittest.TestCase):
    @unittest.skipUnless(os.environ.get("SEMAPRAX"), "set SEMAPRAX to a built compiler")
    def test_programs_agree_and_fusion_removes_the_allocation(self):
        targets = os.environ.get("SEMAPRAX_RECORD_TARGETS", "native").split(",")
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "quick.json"
            measure.main(["--semaprax", os.environ["SEMAPRAX"], "--commit", "test", "--profile", "test",
                          "--quick", "--rounds", "3", "--repetitions", "1", "--output", str(output),
                          *(part for target in targets for part in ("--target", target))])
            document = json.loads(output.read_text())
        self.assertEqual(set(document["targets"]), set(targets))
        self.assertEqual(set(document["unsupported"]), set(measure.UNSUPPORTED))
        for target, record in document["targets"].items():
            self.assertEqual(set(record["controls"]), set(measure.CONTROLS))
            if target == "native":
                heap = record["allocations"]
                self.assertEqual(heap["staged"]["requests_per_round"], 1)
                # Two words for each intermediate record.
                self.assertEqual(heap["staged"]["bytes_per_round"], 16 * measure.QUICK_ROWS)
                for variant in ("fused", "loop"):
                    self.assertEqual(heap[variant]["requests_per_round"], 0)


if __name__ == "__main__":
    unittest.main()
