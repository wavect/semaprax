import sys
from pathlib import Path
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import matrix as m  # noqa: E402
import pairs  # noqa: E402


class BoundaryPlanning(unittest.TestCase):
    def test_extremes_and_pairs(self):
        axes = [m.Axis("x", "i64", -100, 100, (0,)), m.Axis("b", "bool", 0, 1, ())]
        rows, obligations = pairs.plan(axes, 16)
        self.assertIn((100, 1), rows)
        self.assertEqual(len(obligations), 14)
        self.assertEqual(rows, pairs.plan(axes, 16)[0])

    def test_empty_and_budget(self):
        self.assertEqual(pairs.plan([m.Axis("x", "i64", 0, -1, ())], 4), ([], set()))
        rows, obligations = pairs.plan(
            [m.Axis("x", "i64", 0, 100, ()), m.Axis("y", "i64", 0, 100, ())], 1
        )
        self.assertEqual(rows, [(100, 100)])
        self.assertGreater(len(obligations), 1)

    def test_small_budgets_spread_both_axes_and_visit_the_opposite_corner(self):
        for dimensions in (2, 3, 8):
            axes = [m.Axis(str(i), "i64", 0, 100, ()) for i in range(dimensions)]
            rows, _ = pairs.plan(axes, 4)
            self.assertEqual(rows[:2], [(100,) * dimensions, (0,) * dimensions])
            for column in zip(*rows, strict=True):
                self.assertEqual(set(column), {0, 1, 99, 100})
            self.assertEqual(
                len(set.union(*(pairs.interactions(r) for r in rows))),
                4 * dimensions + 4 * dimensions * (dimensions - 1) // 2,
            )
            self.assertEqual(pairs.plan(axes, 3, True)[0][-1], (50,) * dimensions)

    def test_sparse_domains_and_high_arity(self):
        axes = [m.Axis(str(i), "i64", m.LOW, m.HIGH, (-1, 0, 1)) for i in range(8)]
        rows, required = pairs.plan(axes, 256, True)
        self.assertEqual(len(required), 8 * 5 + 28 * 25)
        self.assertEqual(set.union(*(pairs.interactions(r) for r in rows)), required)
        self.assertTrue(all(v not in (-1, 0, 1) for row in rows for v in row))
        self.assertEqual(
            pairs.plan([m.Axis("a", "i64", 12, 12, ())], 1, True), ([(12,)], {(0, 12)})
        )
        with self.assertRaises(ValueError):
            pairs.plan(axes, 0)


class LiveBoundaryAudit(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        import os

        cls.compiler = os.environ.get("SPX")
        cls.scratch = os.environ.get("SEMAPRAX_AUDIT_SCRATCH")
        if not cls.compiler or not cls.scratch:
            raise unittest.SkipTest("SPX and SEMAPRAX_AUDIT_SCRATCH required")

    def setUp(self):
        import tempfile

        self.tmp = tempfile.TemporaryDirectory(dir=self.scratch)
        self.addCleanup(self.tmp.cleanup)
        self.work = Path(self.tmp.name)
        self.source = self.work / "wide.spx"
        self.source.write_text("""module wide;

@id("wide.edge")
fn edge(x: i64, y: i64) -> i64
    requires x >= 0
    requires x <= 100
    requires y >= 0
    requires y <= 100
    ensures result == x
{
    if x == 100 && y == 100 { x + 1 } else { x }
}

@id("app.main")
fn main() -> i64
{
    0
}
""")

    def invoke(self, *extra):
        import subprocess

        return subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                str(Path(pairs.__file__).resolve()),
                "--compiler",
                self.compiler,
                "--source",
                str(self.source),
                "--scratch",
                str(self.work),
                "--function",
                "wide.edge",
                *extra,
            ],
            capture_output=True,
            timeout=120,
        )

    def test_corner_failure_is_observed_and_not_credited(self):
        import json

        out = self.invoke("--max-cases", "16", "--strict")
        self.assertEqual(out.returncode, 1, out.stderr)
        report = json.loads(out.stdout)
        self.assertEqual(report["schema"], "semaprax.boundary-pairs.v1")
        self.assertEqual(report["authority"], "none")
        corner = next(r for r in report["rows"] if r["arguments"] == ["100", "100"])
        self.assertEqual(corner["exit"], 1)
        self.assertEqual(corner["evidence"]["site"]["phase"], "ensures")
        self.assertLess(report["covered"], report["obligations"])
        self.assertTrue(report["uncovered"])

    def test_clean_replay_tamper_source_drift_and_brief(self):
        import json

        self.source.write_text(
            self.source.read_text().replace("x + 1 } else", "x } else")
        )
        out = self.invoke("--max-cases", "16", "--strict")
        self.assertEqual(out.returncode, 0, out.stderr)
        report = json.loads(out.stdout)
        self.assertEqual(report["covered"], report["obligations"])
        receipt = self.work / "receipt.json"
        receipt.write_bytes(out.stdout)
        replay = self.invoke("--max-cases", "16", "--strict", "--verify", str(receipt))
        self.assertEqual(replay.returncode, 0, replay.stderr)
        self.assertEqual(replay.stdout, out.stdout)
        brief = self.invoke(
            "--max-cases", "16", "--strict", "--brief", "--verify", str(receipt)
        )
        self.assertEqual(brief.returncode, 0, brief.stderr)
        self.assertEqual(
            json.loads(brief.stdout)["schema"], "semaprax.boundary-pairs-brief.v1"
        )
        receipt.write_bytes(out.stdout + b" ")
        self.assertEqual(
            self.invoke("--max-cases", "16", "--verify", str(receipt)).returncode, 2
        )
        receipt.write_bytes(out.stdout)
        self.source.write_text(self.source.read_text() + "\n// drift\n")
        self.assertEqual(
            self.invoke("--max-cases", "16", "--verify", str(receipt)).returncode, 2
        )

    def test_budget_and_unknown_identity_fail_closed(self):
        import json
        import subprocess

        self.source.write_text(
            self.source.read_text().replace("x + 1 } else", "x } else")
        )
        out = self.invoke("--max-cases", "1", "--strict")
        self.assertEqual(out.returncode, 1, out.stderr)
        self.assertLess(
            json.loads(out.stdout)["covered"], json.loads(out.stdout)["obligations"]
        )
        bad = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                str(Path(pairs.__file__).resolve()),
                "--compiler",
                self.compiler,
                "--source",
                str(self.source),
                "--scratch",
                str(self.work),
                "--function",
                "wide.missing",
            ],
            capture_output=True,
            timeout=120,
        )
        self.assertEqual(bad.returncode, 2)
        self.assertEqual(bad.stdout, b"")

    def test_correlated_precondition_does_not_count_rejected_pairs(self):
        import json

        text = self.source.read_text().replace(
            "    ensures result == x", "    requires x <= y\n    ensures result == x"
        )
        self.source.write_text(text.replace("x + 1 } else", "x } else"))
        out = self.invoke("--max-cases", "16", "--strict")
        self.assertEqual(out.returncode, 1, out.stderr)
        report = json.loads(out.stdout)
        self.assertLess(report["covered"], report["obligations"])
        rejected = [r for r in report["rows"] if r["exit"] == 1]
        self.assertTrue(rejected)
        self.assertTrue(
            any(r["evidence"]["site"]["phase"] == "requires" for r in rejected)
        )

    def test_median_and_guided_failure_are_independent(self):
        import json

        self.source.write_text(
            self.source.read_text().replace(
                "x == 100 && y == 100", "x == 50 && y == 50"
            )
        )
        out = self.invoke("--max-cases", "25", "--midpoints", "--strict")
        self.assertEqual(out.returncode, 1, out.stderr)
        report = json.loads(out.stdout)
        self.assertEqual(report["decision"], "counterexample")
        self.assertEqual(
            [r["arguments"] for r in report["rows"] if r["kind"] == "ensures"],
            [["50", "50"]],
        )
        self.assertEqual(report["obligations"], 35)
        self.source.write_text(
            self.source.read_text().replace("x == 50 && y == 50", "x == 0 && y == 0")
        )
        reduced = self.invoke("--max-cases", "1", "--strict", "--brief")
        self.assertEqual(reduced.returncode, 1, reduced.stderr)
        short = json.loads(reduced.stdout)
        self.assertEqual(short["counts"]["returned"], 1)
        self.assertEqual(short["decision"], "counterexample")
        self.assertEqual(short["guided"], "counterexample")

    def test_mixed_and_empty(self):
        import json

        mixed = (
            Path(__file__).resolve().parents[2]
            / "benchmarks/cross-language-v1/intent/mixed.spx"
        )
        self.source.write_text(mixed.read_text().replace("mixed", "wide"))
        result = self.invoke("--strict")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertEqual(json.loads(result.stdout)["counts"]["ensures"], 1)
        self.source.write_text(self.source.read_text().replace("x <= 100", "x < 0"))
        empty = self.invoke("--strict")
        self.assertEqual(empty.returncode, 1, empty.stderr)
        self.assertEqual(json.loads(empty.stdout)["rows"], [])
