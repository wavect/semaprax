"""Opt-in real-compiler signed extrema proof and replay regressions."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
SPX = os.environ.get("SPX")
GOOD = """module extrema;
@id("extrema.safe")
fn safe(x: i64) -> i64
    ensures result >= 0
{
    if x == -9223372036854775807 - 1 { 0 } else { i64_abs(x) }
}
@id("extrema.bounds")
fn bounds(x: i64) -> i64
    ensures result == x
{
    i64_max(i64_min(x, 9223372036854775807), -9223372036854775807 - 1)
}
@id("app.main")
fn main() -> i64 ensures result == 0 { 0 }
"""


def failing(body, requires=(), ensures="result == 0"):
    clauses = "".join(f"    requires {clause}\n" for clause in requires)
    return f"""module extrema;
@id("extrema.fail")
fn fail(x: i64) -> i64
{clauses}    ensures {ensures}
{{
    {body}
}}
@id("app.main")
fn main() -> i64 ensures result == 0 {{ 0 }}
"""


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and local z3-solver required",
)
class LiveSignedExtrema(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name).resolve()
        self.source = self.work / "extrema.spx"

    def run_proof(self, command, source, status, *options):
        self.source.write_text(source)
        proc = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                HERE / command,
                "--compiler",
                SPX,
                "--scratch",
                self.work,
                "--source",
                self.source,
                *options,
            ],
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=120,
        )
        self.assertEqual(proc.returncode, status, (proc.stderr, proc.stdout[-900:]))
        self.assertEqual(proc.stderr, b"")
        return json.loads(proc.stdout)

    def test_signed_extrema_all_inputs_and_lazy_abs(self):
        for command in ("prove_calls.py", "verify_contracts.py"):
            with self.subTest(command=command):
                report = self.run_proof(command, GOOD, 0)
                self.assertEqual(report["status"], "proved")
                self.assertEqual(
                    {row["id"]: row["status"] for row in report["functions"]},
                    {
                        "extrema.safe": "proved",
                        "extrema.bounds": "proved",
                        "app.main": "proved",
                    },
                )

    def test_inductive_magnitude_of_a_clamped_value(self):
        source = """module extrema;
@id("extrema.limit")
fn limit(n: i64, x: i64) -> i64
    requires n >= 0
    ensures result == i64_abs(i64_max(-42, i64_min(x, 42)))
{
    if n == 0 { i64_min(42, i64_abs(i64_max(-42, x))) } else { limit(n - 1, x) }
}
@id("app.main")
fn main() -> i64 ensures result == 42 { limit(3, -95) }
"""
        default = self.run_proof("verify_contracts.py", source, 4)
        limit = next(r for r in default["functions"] if r["id"] == "extrema.limit")
        edge = next(o for o in limit["obligations"] if o["phase"] == "decrease")
        self.assertEqual(edge["reason"], "rank rejected")
        self.assertLess(int(edge["args"][1]), 0)
        report = self.run_proof("verify_contracts.py", source, 0, "--rank-prefix", "1")
        self.assertEqual(report["engine"], "induction")
        self.assertEqual(report["status"], "proved")
        row = next(r for r in report["functions"] if r["id"] == "extrema.limit")
        self.assertIn("decrease", [o["phase"] for o in row["obligations"]])

    def test_variable_limits_need_an_ordering_guarantee(self):
        source = """module extrema;
@id("extrema.bound")
fn bound(x: i64, low: i64, high: i64) -> i64
    ensures result == if x < low { low } else if x > high { high } else { x }
{
    i64_min(i64_max(x, low), high)
}
@id("app.main")
fn main() -> i64 ensures result == 0 { 0 }
"""
        report = self.run_proof("verify_contracts.py", source, 3)
        row = next(r for r in report["functions"] if r["id"] == "extrema.bound")
        failed = next(o for o in row["obligations"] if o["status"] == "refuted")
        self.assertEqual(failed["phase"], "ensures")
        x, low, high = map(int, failed["args"])
        self.assertGreater(low, high)
        self.assertLess(x, low)
        self.assertEqual(failed["replay"]["mode"], "interpreter_trace")

    def test_signed_extrema_eager_failures_and_bad_result(self):
        cases = (
            (
                failing(
                    "i64_min(42, i64_abs(i64_max(x, -9223372036854775807 - 1)))",
                    ("x == -9223372036854775807 - 1",),
                ),
                "semaprax.arithmetic.v1",
                8,
                "body",
            ),
            (
                failing("i64_min(1 / x, -5)", ("x == 0",)),
                "semaprax.arithmetic.v1",
                4,
                "body",
            ),
            (
                failing(
                    "i64_min(41, i64_abs(i64_max(-42, x)))",
                    ensures="result == i64_abs(i64_max(-42, i64_min(x, 42)))",
                ),
                "semaprax.contract.v1",
                2,
                "ensures",
            ),
            (
                failing("i64_max(0, -1)", ensures="result == -1"),
                "semaprax.contract.v1",
                2,
                "ensures",
            ),
        )
        for text, domain, code, phase in cases:
            with self.subTest(domain=domain, code=code):
                report = self.run_proof("prove_calls.py", text, 3)
                row = next(
                    row for row in report["functions"] if row["id"] == "extrema.fail"
                )
                failure = next(
                    item for item in row["obligations"] if item["status"] == "refuted"
                )
                self.assertEqual(failure["phase"], phase)
                self.assertEqual(failure["replay"]["mode"], "interpreter_trace")
                status = failure["replay"]["status"]
                self.assertEqual((status["domain_id"], status["code"]), (domain, code))

    def test_signed_extrema_refinement_detects_changed_return(self):
        before = failing("i64_min(x, 0)", ensures="result <= 0")
        after = failing("i64_min(x, -1)", ensures="result <= 0")
        old, new = self.work / "before.spx", self.work / "after.spx"
        old.write_text(before)
        new.write_text(after)
        proc = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                HERE / "refinement.py",
                "--compiler",
                SPX,
                "--scratch",
                self.work,
                "--before",
                old,
                "--after",
                new,
                "--root",
                "extrema.fail",
                "--bitwise",
                "--same-return",
            ],
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=120,
        )
        self.assertEqual(proc.returncode, 3, (proc.stderr, proc.stdout[-900:]))
        self.assertEqual(proc.stderr, b"")
        report = json.loads(proc.stdout)
        self.assertEqual(report["violations"], ["changed_return"])
        query = next(q for q in report["queries"] if q["name"] == "changed_return")
        self.assertEqual(query["status"], "sat")
        self.assertNotEqual(
            query["checks"]["before"]["actual"], query["checks"]["after"]["actual"]
        )
        self.assertTrue(report["observations"])


if __name__ == "__main__":
    unittest.main()
