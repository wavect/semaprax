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
import body_proof  # noqa: E402
import body_terms  # noqa: E402
import call_proof  # noqa: E402
import contradiction  # noqa: E402
import review  # noqa: E402
from test_prove_live import SPX, Z3, source  # noqa: E402


class ContradictionTest(unittest.TestCase):
    def explain(self, pre, args):
        node = {"requires_graph": [{"id": f"c{i}"} for i in range(len(pre))]}
        with patch.object(
            body_terms, "lower", return_value=SimpleNamespace(pre=pre, args=args)
        ):
            return contradiction.explain(node)

    def test_irrelevant_and_competing_cores_match_existing_call_attribution(self):
        x = z3.BitVec("x0", 64)
        t = z3.BoolVal(True)
        pre = [(x > 0, t), (x < 0, t), (x == 2, t), (x == 3, t), (x < 10, t)]
        result = self.explain(pre, [x])
        old = call_proof.core(
            [z3.And(s, v) for v, s in pre],
            [{"id": f"c{i}"} for i in range(len(pre))],
            [x],
        )
        self.assertEqual(result["status"], "explained")
        self.assertEqual(
            [r["index"] for r in result["core"]], [r["index"] for r in old]
        )
        self.assertEqual(len(result["necessity"]), len(result["core"]))
        self.assertTrue(all(len(row["arguments"]) == 1 for row in result["necessity"]))

    def test_single_false_and_satisfiable(self):
        t = z3.BoolVal(True)
        self.assertEqual(
            self.explain([(z3.BoolVal(False), t)], [])["core"],
            [{"index": 0, "id": "c0"}],
        )
        self.assertEqual(self.explain([(t, t)], [])["status"], "satisfiable")

    def test_guard_deletion_and_unknown_fail_closed(self):
        x = z3.BitVec("x0", 64)
        t = z3.BoolVal(True)
        pre = [(x != 0, t), (x / x == 2, x != 0)]
        self.assertEqual(self.explain(pre, [x])["status"], "inconclusive")
        with patch.object(body_proof, "_check", return_value=("unknown", None)):
            self.assertEqual(self.explain([(t, t)], [])["status"], "inconclusive")

    def test_receipt_limits_and_replay(self):
        report = {"root": "f", "explanation": {"status": "inconclusive"}}
        raw = contradiction.render(report, False, review.MAX_REPORT)
        self.assertEqual(
            contradiction.render(report, False, review.MAX_REPORT, raw), raw
        )
        with self.assertRaises(ValueError):
            contradiction.render(report, False, review.MAX_REPORT, raw + b" ")
        with self.assertRaises(ValueError):
            contradiction.render(report, False, 1)


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and Z3, "set absolute SPX and install z3-solver"
)
class LiveContradiction(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name).resolve()

    def invoke(self, text, code, *options):
        path = self.work / "source.spx"
        path.write_text(text)
        proc = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                str(Path(contradiction.__file__).resolve()),
                "--compiler",
                SPX,
                "--source",
                str(path),
                "--scratch",
                str(self.work),
                "--root",
                "rates.rate",
                *map(str, options),
            ],
            capture_output=True,
            timeout=120,
        )
        self.assertEqual(proc.returncode, code, proc.stderr)
        self.assertEqual(path.read_text(), text)
        if code == 2:
            self.assertFalse(proc.stdout)
            self.assertIn(b"refused", proc.stderr)
        else:
            self.assertFalse(proc.stderr)
            self.assertEqual(review.encode(json.loads(proc.stdout)), proc.stdout)
        return proc.stdout

    def test_core_receipt_and_refusals(self):
        text = source(requires=("x > 0", "x < 0", "x < 10"))
        raw = self.invoke(text, 0)
        result = json.loads(raw)["explanation"]
        self.assertEqual(result["status"], "explained")
        self.assertEqual([c["index"] for c in result["core"]], [0, 1])
        self.assertTrue(all(c["id"] for c in result["core"]))
        self.assertEqual(len(result["necessity"]), 2)
        receipt = self.work / "receipt.json"
        receipt.write_bytes(raw)
        self.assertEqual(self.invoke(text, 0, "--verify", receipt), raw)
        compact = json.loads(self.invoke(text, 0, "--verify", receipt, "--compact"))
        self.assertEqual(compact["full"], review.digest(raw))
        self.invoke(text + "\n", 2, "--verify", receipt)
        receipt.write_bytes(raw + b" ")
        self.invoke(text, 2, "--verify", receipt)
        self.invoke(text, 2, "--max-bytes", "1")
        self.invoke("invalid", 2)

    def test_satisfiable_and_guarded_division(self):
        self.assertEqual(
            json.loads(self.invoke(source(), 0))["explanation"]["status"], "satisfiable"
        )
        guarded = source(requires=("x != 0", "x / x == 2"))
        self.assertEqual(
            json.loads(self.invoke(guarded, 4))["explanation"]["status"], "inconclusive"
        )


if __name__ == "__main__":
    unittest.main()
