import unittest
import os
import subprocess
import tempfile
from pathlib import Path

from check import expected, main_source, source_for, vector


class CollectionOracleTests(unittest.TestCase):
    def test_duplicates_and_uneven_vectors(self):
        self.assertEqual(expected("v014", ([3, 1, 4, 1, 5], 1)), 1)
        self.assertEqual(expected("v018", ([1, 1, 1], 1)), 0)
        self.assertEqual(expected("v019", ([3, -1, 3],)), [-1, 3, 3])
        self.assertEqual(expected("v020", ([1, 4, 8], [2])), [1, 2, 4, 8])
        self.assertEqual(expected("v020", ([], [])), [])

    def test_constructor_retains_order_signed_values_and_empty_inputs(self):
        self.assertEqual(vector("values", []), "    let values = vec_of<i64>();\n")
        self.assertEqual(
            vector("items", [-1000, 1, 1, 1000]),
            "    let items = vec_of<i64>(-1000, 1, 1, 1000);\n",
        )
        with self.assertRaises(ValueError):
            vector("values; injection", [0])
        self.assertEqual(vector("other", [0] * 32).count("0"), 32)

    def test_refuse_bad_inputs_and_markers(self):
        for data in ([True], [1001], [0] * 33):
            with self.subTest(data=data), self.assertRaises(ValueError):
                vector("items", data)
        marker = b'@id("app.main")\n'
        for source in (b"", marker + marker):
            with self.assertRaises(ValueError):
                source_for(source, "    0")
        rendered = source_for(marker, main_source("v019", ([7],), 0))
        self.assertIn(b"bubble_sort(values, 1usize)", rendered)
        self.assertIn(b"vec_get<i64>(sorted_values, 0usize)", rendered)

    @unittest.skipUnless(os.getenv("SPX"), "set SPX for checked length failures")
    def test_returning_a_vector_with_the_wrong_length_is_refused(self):
        for task, original in [
            ("v019", "ensures vec_len<i64>(result) == n"),
            (
                "v020",
                "ensures vec_len<i64>(result) == vec_len<i64>(left) + vec_len<i64>(right)",
            ),
        ]:
            with self.subTest(task=task), tempfile.TemporaryDirectory() as work:
                source = Path(__file__).with_name(task + ".spx").read_text()
                self.assertEqual(source.count(original), 1)
                wrong = source.replace(original, original + " + 1usize")
                path = Path(work) / "wrong.spx"
                path.write_text(wrong)
                proc = subprocess.run(
                    [os.environ["SPX"], "run", path], capture_output=True, timeout=30
                )
                self.assertEqual(proc.returncode, 1)
                self.assertEqual(proc.stdout, b"")
                self.assertIn(
                    b"semaprax.status.v1/semaprax.contract.v1/2 ", proc.stderr
                )


if __name__ == "__main__":
    unittest.main()
