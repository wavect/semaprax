"""Live checks for selected rank columns across variant payloads."""

import importlib.util
import os
from pathlib import Path
import tempfile
import unittest

import verify_contracts as verify

HERE = Path(__file__).resolve().parent
SPX = os.environ.get("SPX")


def mutual_grid():
    source = (HERE / "variant-grid.spx").read_text()
    prefix, rest = source.split('@id("grid.scan")')
    scan, main = rest.split('@id("app.main")')
    scan = scan.replace(
        "fn scan(grid: Grid)", "fn scan(grid: Grid, flag: bool, extra: i64)"
    )
    scan = scan.replace(
        "        Grid::Cell { rows: r, mark: m, columns: c } if c > 0 => scan(Grid::Cell { rows: r, mark: m, columns: c - 1 }),\n",
        "",
    )
    scan = scan.replace("columns: 3 })", "columns: 3 }, flag, extra)")
    main = main.replace("columns: 3 }))", "columns: 3 }, true, -7))")
    return (
        prefix
        + '@id("grid.scan")'
        + scan.replace("=> scan(", "=> next(")
        + '@id("grid.next")'
        + scan.replace("fn scan(", "fn next(")
        + '@id("app.main")'
        + main
    )


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and local z3-solver required",
)
class LiveVariantRankPrefix(unittest.TestCase):
    def test_variant_prefix_mutual_signed_payload_and_stall(self):
        source = mutual_grid()
        with tempfile.TemporaryDirectory() as work:
            path = Path(work).resolve() / "mutual.spx"

            def run(text):
                path.write_text(text)
                return verify.generate(
                    Path(SPX), path, variant_induction=True, variant_rank_prefix=1
                )

            report = run(source)
            self.assertEqual(report["engine"], "variant_induction")
            self.assertEqual(report["status"], "proved")
            for row in report["functions"]:
                if row["id"] in ("grid.scan", "grid.next"):
                    self.assertEqual(row["rank"], [0])
                    self.assertEqual(row["component"], ["grid.next", "grid.scan"])
                    self.assertTrue(
                        any(o["reason"] == "strict descent" for o in row["obligations"])
                    )

            for changed in (
                source.replace("r - 1", "r", 1),
                source.replace("r >= 0 && c >= 0", "c >= 0").replace("r > 0", "r >= 0"),
            ):
                with self.subTest(changed=changed):
                    blocked = run(changed)
                    self.assertEqual(blocked["status"], "incomplete")
                    self.assertTrue(
                        any(
                            o["reason"] == "rank rejected"
                            for row in blocked["functions"]
                            for o in row["obligations"]
                        )
                    )

    def test_short_rank_on_each_end_of_mutual_edges(self):
        # scan has three columns and next has two. Both edges must reject
        # width three, even when the first column alone would suffice.
        source = (
            mutual_grid()
            .replace(
                "fn next(grid: Grid, flag: bool, extra: i64)",
                "fn next(grid: Grid, flag: bool)",
            )
            .replace("}, flag, extra)", "}, flag)", 1)
            .replace("}, flag, extra)", "}, flag, 0)")
        )
        with tempfile.TemporaryDirectory() as work:
            path = Path(work).resolve() / "short.spx"
            path.write_text(source)
            report = verify.generate(
                Path(SPX), path, variant_induction=True, variant_rank_prefix=3
            )
            self.assertEqual(report["status"], "incomplete")
            rejected = {
                row["id"]: row["rank"]
                for row in report["functions"]
                if any(o["reason"] == "incompatible rank" for o in row["obligations"])
            }
            self.assertEqual(rejected, {"grid.scan": [0, 2], "grid.next": [0]})


if __name__ == "__main__":
    unittest.main()
