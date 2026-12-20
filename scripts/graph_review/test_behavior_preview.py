import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from types import SimpleNamespace
from unittest.mock import patch

if importlib.util.find_spec("z3") is None:
    raise unittest.SkipTest("optional z3-solver required")

import z3  # noqa: E402
import behavior_preview as preview  # noqa: E402
import body_terms  # noqa: E402
import review  # noqa: E402
from test_prove_live import SPX, Z3, source  # noqa: E402


class BehaviorPreviewTest(unittest.TestCase):
    def compare(self, left, right):
        with patch.object(body_terms, "lower", side_effect=[left, right]):
            return preview.symbolic({}, {})

    def test_outside_small_lattice_and_multiargument(self):
        x, y = z3.BitVec("x0", 64), z3.Bool("x1")
        yes = z3.BoolVal(True)

        def terms(body):
            return SimpleNamespace(
                args=[x, y], pre=[(z3.And(x == 1234567, y), yes)], body=(body, yes)
            )

        result = self.compare(terms(x), terms(x + 1))
        self.assertEqual(result["status"], "difference")
        self.assertEqual(result["arguments"], ["1234567", "true"])
        self.assertEqual(result["predicted"], ["1234567", "1234568"])

    def test_boolean_disjoint_and_equal(self):
        x = z3.Bool("x0")
        yes = z3.BoolVal(True)

        def terms(pre, body):
            return SimpleNamespace(args=[x], pre=[(pre, yes)], body=(body, yes))

        self.assertEqual(
            self.compare(terms(x, x), terms(z3.Not(x), x))["status"], "disjoint"
        )
        self.assertEqual(
            self.compare(terms(yes, x), terms(yes, x))["status"], "no_difference_found"
        )
        self.assertEqual(
            self.compare(terms(yes, x), terms(yes, z3.Not(x)))["status"], "difference"
        )

    def test_unsupported_and_unknown(self):
        with patch.object(body_terms, "lower", side_effect=ValueError):
            self.assertEqual(preview.symbolic({}, {})["status"], "unsupported")
        t = SimpleNamespace(args=[], pre=[], body=(z3.BoolVal(True), z3.BoolVal(True)))
        with (
            patch.object(body_terms, "lower", side_effect=[t, t]),
            patch.object(z3, "Solver") as solver,
        ):
            solver.return_value.check.return_value = z3.unknown
            self.assertEqual(preview.symbolic({}, {})["status"], "unknown")

    def test_receipt_replay_and_bounds(self):
        report = {"root": "f", "comparison": {"status": "unknown"}}
        raw = preview.render(report, False, review.MAX_REPORT)
        self.assertEqual(preview.render(report, False, review.MAX_REPORT, raw), raw)
        with self.assertRaises(ValueError):
            preview.render(report, False, review.MAX_REPORT, b"stale")
        with self.assertRaises(ValueError):
            preview.render(report, False, 1)


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and Z3, "set absolute SPX and install z3-solver"
)
class LiveBehaviorPreview(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name).resolve()

    def invoke(self, before, after, code, *options):
        old, new = self.work / "before.spx", self.work / "after.spx"
        old.write_text(before)
        new.write_text(after)
        proc = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                str(Path(preview.__file__).resolve()),
                "--compiler",
                SPX,
                "--scratch",
                str(self.work),
                "--root",
                "rates.rate",
                "--before",
                str(old),
                "--after",
                str(new),
                *map(str, options),
            ],
            capture_output=True,
            timeout=120,
        )
        self.assertEqual(proc.returncode, code, proc.stderr)
        self.assertEqual(old.read_text(), before)
        self.assertEqual(new.read_text(), after)
        if code == 2:
            self.assertFalse(proc.stdout)
            self.assertIn(b"refused", proc.stderr)
        else:
            self.assertFalse(proc.stderr)
            self.assertEqual(review.encode(json.loads(proc.stdout)), proc.stdout)
        return proc.stdout

    def test_live_difference_and_receipt_replay(self):
        before = source(requires=("x == 1234567",), ensures=("result >= 0",))
        after = source(requires=("x == 1234567",), ensures=("result >= 0",), body="1")
        raw = self.invoke(before, after, 3)
        report = json.loads(raw)
        comparison = report["comparison"]
        self.assertEqual(comparison["arguments"], ["1234567"])
        self.assertEqual(comparison["predicted"], ["0", "1"])
        self.assertEqual(
            [o["outcome"]["value"] for o in comparison["observations"]], ["0", "1"]
        )
        self.assertTrue(
            all(o["outcome"]["kind"] == "returned" for o in comparison["observations"])
        )
        prior = self.work / "receipt.json"
        prior.write_bytes(raw)
        self.assertEqual(self.invoke(before, after, 3, "--verify", prior), raw)
        compact = json.loads(
            self.invoke(before, after, 3, "--verify", prior, "--compact")
        )
        self.assertEqual(compact["full"], review.digest(raw))
        self.invoke(before + "\n", after, 2, "--verify", prior)
        prior.write_bytes(raw + b" ")
        self.invoke(before, after, 2, "--verify", prior)
        self.invoke(before, after, 2, "--max-bytes", "1")

    def test_disjoint_unproved_and_bad_source(self):
        before = source(requires=("x == 1",))
        after = source(requires=("x == 2",))
        self.assertEqual(
            json.loads(self.invoke(before, after, 4))["comparison"]["status"],
            "disjoint",
        )
        self.assertEqual(
            json.loads(self.invoke(before, source(ensures=()), 4))["comparison"][
                "status"
            ],
            "unproved",
        )
        self.invoke(before, "invalid", 2)


if __name__ == "__main__":
    unittest.main()
