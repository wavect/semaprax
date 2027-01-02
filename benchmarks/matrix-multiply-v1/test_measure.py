"""Focused gate of the matrix benchmark. SEMAPRAX names a built compiler;
SEMAPRAX_MATRIX_TARGETS is a comma-separated list, `native` by default."""
import json
import os
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import measure


class Oracle(unittest.TestCase):
    def test_controls_cover_success_fallback_and_first_failure(self):
        answers = {name: measure.expected(kind, shape)
                   for name, (kind, shape, _) in measure.CONTROLS.items()}
        self.assertEqual(answers.pop("first-failure"), measure.ADD)
        self.assertTrue(all(isinstance(answer, int) for answer in answers.values()), answers)
        self.assertEqual((answers["empty-rows"], answers["empty-cols"]), (0, 0))

    def test_paths_follow_the_overflow_bound(self):
        for name, (kind, shape, path) in measure.CONTROLS.items():
            left, right = measure.inputs(kind, shape)
            bound = shape[1] * max(map(abs, left), default=0) * max(map(abs, right), default=0)
            self.assertEqual(path, 1 if bound <= measure.I64_MAX else 2, name)

    def test_a_tile_would_select_the_other_failure(self):
        left, right = measure.inputs(measure.FAILING, (2, 3, 5))
        self.assertGreater(left[0] * right[1], measure.I64_MAX)
        self.assertLessEqual(left[0] * right[0], measure.I64_MAX)

    def test_wrong_results_are_refused(self):
        row = {"exit": 0, "stdout": "1 8 0", "stderr": ""}
        measure.verify("native", "x", measure.BLOCKED, 1, 8, row)
        for path, answer in ((1, 9), (2, 8), (1, measure.ADD)):
            with self.assertRaises(SystemExit):
                measure.verify("native", "x", measure.BLOCKED, path, answer, row)
        with self.assertRaises(SystemExit):
            measure.verify("native", "x", measure.BLOCKED, 1, 8, {**row, "stderr": "unexpected"})

    def test_nonfinite_deadline_is_refused(self):
        with self.assertRaises(SystemExit):
            measure.arguments(["--semaprax", "spx", "--commit", "test", "--profile", "test",
                               "--output", "unused.json", "--seconds", "nan"])

    def test_selected_failure_must_be_exact(self):
        native = "SEMAPRAX checked arithmetic failure: addition overflow"
        status = ('single-file execution failed with language status '
                  '{"schema":"semaprax.status.v1","domain_id":"semaprax.arithmetic.v1",'
                  '"code":1,"class":"arithmetic","retryable":false} (addition overflow)')
        detail = "\n  fault: x + y in matrix.scalar\n  operands: 1 + 2\n  source: matrix.spx:1:1"
        for target, stderr in (("native", native), ("wasm", "semaprax.arithmetic.v1/1"),
                               ("interpreter", status + detail)):
            row = {"exit": 1, "stdout": "", "stderr": stderr}
            measure.verify(target, "first-failure", measure.SCALAR, 2, measure.ADD, row)
            for changed in ("multiplication overflow\n" + stderr,
                            stderr + "\nsemaprax.arithmetic.v1/3"):
                with self.assertRaises(SystemExit):
                    measure.verify(target, "first-failure", measure.SCALAR, 2, measure.ADD,
                                   {**row, "stderr": changed})
        with self.assertRaises(SystemExit):
            measure.verify("interpreter", "first-failure", measure.SCALAR, 2, measure.ADD,
                           {"exit": 1, "stdout": "", "stderr": status.replace('"code":1', '"code":true') + detail})
        with self.assertRaises(SystemExit):
            measure.verify("native", "first-failure", measure.SCALAR, 2, measure.ADD,
                           {"exit": 1, "stdout": "", "stdout_empty": False, "stderr": native})

    def test_full_workloads_exceed_100k_elements(self):
        for name in ("square-320", "rectangular"):
            rows, inner, _ = measure.FULL[name]
            self.assertGreater(rows * inner, 100_000)

    def test_a_process_is_stopped_at_its_deadline(self):
        with self.assertRaisesRegex(SystemExit, "time limit"):
            measure.run([sys.executable, "-c", "import time; time.sleep(20)"], 0.3, 1024)


class Programs(unittest.TestCase):
    @unittest.skipUnless(os.environ.get("SEMAPRAX"), "set SEMAPRAX to a built compiler")
    def test_both_kernels_agree(self):
        targets = os.environ.get("SEMAPRAX_MATRIX_TARGETS", "native").split(",")
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "quick.json"
            measure.main(["--semaprax", os.environ["SEMAPRAX"], "--commit", "test",
                          "--profile", "test", "--quick", "--rounds", "2", "--repetitions", "1",
                          "--output", str(output),
                          *(part for target in targets for part in ("--target", target))])
            document = json.loads(output.read_text())
        self.assertEqual(sorted(document["targets"]), sorted(set(targets)))
        for target, record in document["targets"].items():
            self.assertEqual(record["builds"], 0 if target == "interpreter" else 1)
            self.assertEqual(set(record["controls"]), set(measure.CONTROLS))
            self.assertEqual(record["controls"]["wide-fallback"]["blocked_path"], "fallback")


if __name__ == "__main__":
    unittest.main()
