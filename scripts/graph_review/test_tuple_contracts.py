"""Opt-in checked tuple-result proof and interpreter replay regression."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

SPX = os.environ.get("SPX", "")
SOLVER = str(Path(sys.executable).absolute())
SOURCE = """module pairs;
@id("pairs.reverse") fn reverse(t:(i64,bool))->(bool,i64)
    ensures result.0 == t.1
    ensures result.1 == t.0
{ let (a, b) = t; (b, a) }
@id("pairs.triple") fn triple(t:(i64,bool,i64))->(i64,bool,i64)
    ensures result.0 == t.2
    ensures result.1 == t.1
    ensures result.2 == t.0
{ let (a, b, c) = t; (c, b, a) }
@id("pairs.four") fn four(t:(i64,bool,i64,bool))->(i64,bool,i64,bool)
    ensures result.0 == (if t.1 { t.0 } else { t.2 })
    ensures result.1 == t.1
    ensures result.2 == t.2
    ensures result.3 == t.3
{ if t.1 { (t.0, t.1, t.2, t.3) } else { (t.2, t.1, t.2, t.3) } }
@id("pairs.scalar") fn scalar(x:i64)->(i64,bool)
    ensures result.0 == x
    ensures result.1 == (x >= 0)
{ (x, x >= 0) }
@id("pairs.same") fn same(t:(i64,i64))->(i64,i64)
    ensures result.0 == t.0
    ensures result.1 == t.1
{ let (a, b) = t; (a, b) }
@id("app.main") fn main()->i64 { 0 }
"""
OVERFLOW = """module tuple_overflow;
@id("tuple_overflow.make") fn make(x:i64)->(i64,i64)
    requires x == 9223372036854775807
    ensures result.0 == 0
{ (x + 1, x * x) }
@id("app.main") fn main()->i64 { 0 }
"""
OWNED = """module tuple_owned;
@id("tuple_owned.make") fn make(x:i64)->(i64,string)
    ensures result.0 == x
{ (x, "owned") }
@id("app.main") fn main()->i64 { 0 }
"""


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and local z3-solver required",
)
class TupleContracts(unittest.TestCase):
    def test_tuple_proofs_failures_and_replay(self):
        with tempfile.TemporaryDirectory(prefix="tuple-contracts-") as work:
            root = Path(work).resolve()
            source, receipt = root / "input.spx", root / "receipt.json"

            def run(text, code, *extra):
                source.write_text(text)
                result = subprocess.run(
                    [
                        SPX,
                        "verify",
                        "--contracts",
                        str(source),
                        "--solver",
                        SOLVER,
                        "--scratch",
                        str(root),
                        "--full",
                        *map(str, extra),
                    ],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(
                    result.returncode, code, (result.stdout[-1000:], result.stderr)
                )
                if code == 2:
                    self.assertEqual(result.stdout, b"")
                    return None, None
                return result.stdout, json.loads(result.stdout)

            options = ("--exercise", "--exercise-limit", "5", "--strict-coverage")
            raw, good = run(SOURCE, 0, *options)
            self.assertEqual(good["exercise"]["status"], "passed")
            self.assertEqual(good["exercise"]["covered"], 5)
            for row in good["exercise"]["functions"]:
                (case,) = row["cases"]
                self.assertIs(case["exact_tuple_match"], True)
                self.assertEqual(case["expected"]["tuple"], row["return_type"])
                names = [f["id"].rsplit(".", 1)[1] for f in case["expected"]["fields"]]
                self.assertEqual(
                    names, ["first", "second", "third", "fourth"][: len(names)]
                )
            self.assertEqual(good["status"], "proved")
            rows = {r["id"]: r for r in good["analysis"]["functions"]}
            for id in (
                "pairs.reverse",
                "pairs.triple",
                "pairs.four",
                "pairs.scalar",
                "pairs.same",
            ):
                self.assertEqual(rows[id]["status"], "proved")
            receipt.write_bytes(raw)
            replay, _ = run(SOURCE, 0, *options, "--replay", receipt)
            self.assertEqual(replay, raw)
            altered = json.loads(raw)
            altered["analysis"]["functions"][0]["status"] = "refuted"
            receipt.write_text(
                json.dumps(altered, sort_keys=True, separators=(",", ":")) + "\n"
            )
            run(SOURCE, 2, *options, "--replay", receipt)

            wrong = SOURCE.replace(
                "{ let (a, b) = t; (a, b) }", "{ let (a, b) = t; (b, a) }"
            )
            self.assertNotEqual(wrong, SOURCE)
            refuted, bad = run(wrong, 3)
            receipt.write_bytes(refuted)
            self.assertEqual(run(wrong, 3, "--replay", receipt)[0], refuted)
            row = next(
                r for r in bad["analysis"]["functions"] if r["id"] == "pairs.same"
            )
            self.assertEqual(row["status"], "refuted")
            witness = row["witness"]["replay"]
            self.assertEqual(witness["mode"], "interpreter_trace")
            self.assertEqual(witness["function"], "pairs.same")
            self.assertEqual(witness["phase"], "ensures")
            self.assertEqual(witness["status"]["domain_id"], "semaprax.contract.v1")
            self.assertEqual(witness["status"]["code"], 2)
            self.assertTrue(witness["trace"])

            for text, expected_code in [
                (OVERFLOW, 1),
                (OVERFLOW.replace("(x + 1, x * x)", "(x * x, x + 1)"), 3),
            ]:
                _, failure = run(text, 3)
                row = next(
                    r
                    for r in failure["analysis"]["functions"]
                    if r["id"] == "tuple_overflow.make"
                )
                replay = row["witness"]["replay"]
                self.assertEqual(replay["mode"], "interpreter_trace")
                self.assertEqual(replay["phase"], "body")
                self.assertEqual(
                    replay["status"]["domain_id"], "semaprax.arithmetic.v1"
                )
                self.assertEqual(replay["status"]["code"], expected_code)
            nested = OWNED.replace("(i64,string)", "(i64,(i64,bool))").replace(
                '(x, "owned")', "(x,(x,true))"
            )
            run(nested, 2)
            _, deferred = run(OWNED, 4)
            self.assertEqual(deferred["status"], "incomplete")
            self.assertEqual(
                deferred["analysis"]["functions"][0]["reason"],
                "unsupported_record_signature",
            )

    def test_unknown_does_not_prove_a_tuple(self):
        sys.path.insert(0, str(Path(__file__).resolve().parent))
        self.addCleanup(sys.path.pop, 0)
        import compiler_verify
        import record_contracts

        with tempfile.TemporaryDirectory(prefix="tuple-unknown-") as work:
            source = Path(work).resolve() / "input.spx"
            source.write_text(SOURCE)
            with patch.object(
                record_contracts, "solve", return_value=("unknown", None, None)
            ):
                code, raw = compiler_verify.verify(Path(SPX), source, "full")
            self.assertEqual(code, 4)
            report = json.loads(raw)
            self.assertEqual(report["status"], "incomplete")
            self.assertEqual(
                [r["reason"] for r in report["analysis"]["functions"]],
                ["solver_unknown"] * 5,
            )


if __name__ == "__main__":
    unittest.main()
