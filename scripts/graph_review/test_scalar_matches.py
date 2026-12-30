"""Opt-in real-compiler checks for scalar match proofs and replay."""

from copy import deepcopy
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent

DIRECT = """module scalar;
@id("scalar.classify")
fn classify(x: i64) -> i64
    requires x >= 0
    ensures result == if x == 0 || x == 1 { 7 } else { x }
{
    match x { 0 | 1 => 7, n if n / n == 1 => n, _ => 0, }
}
@id("scalar.invert")
fn invert(flag: bool) -> bool
    ensures result == !flag
{
    match flag { true => false, _ => true, }
}
@id("app.main")
fn main() -> i64
    ensures result == 2
{
    if invert(false) { classify(2) } else { 0 }
}
"""

RECURSIVE = """module scalar;
@id("scalar.down")
fn down(n: i64) -> i64
    requires n >= 0
    ensures result == 0
{
    match n { 0 => 0, value if value / value == 1 => down(value - 1), _ => 0, }
}
@id("app.main")
fn main() -> i64 ensures result == 0 { down(3) }
"""


@unittest.skipUnless(
    os.environ.get("SPX") and importlib.util.find_spec("z3"), "SPX and Z3 required"
)
class LiveScalarMatches(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name).resolve()
        self.path = self.root / "match.spx"

    def run_check(self, text, code):
        self.path.write_text(text)
        proc = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                HERE / "verify_contracts.py",
                "--compiler",
                os.environ["SPX"],
                "--scratch",
                self.root,
                "--source",
                self.path,
            ],
            capture_output=True,
            timeout=120,
        )
        self.assertEqual(proc.returncode, code, (proc.stderr, proc.stdout[-900:]))
        self.assertEqual(proc.stderr, b"")
        return json.loads(proc.stdout)

    def test_scalar_match_guard_or_pattern_bool_and_direct_caller(self):
        report = self.run_check(DIRECT, 0)
        self.assertEqual(report["engine"], "calls")
        self.assertEqual(report["status"], "proved")
        rows = {r["id"]: r for r in report["functions"]}
        self.assertEqual(
            rows["app.main"]["dependencies"], ["scalar.classify", "scalar.invert"]
        )
        self.assertTrue(all(row["status"] == "proved" for row in rows.values()))

        bad = DIRECT.replace("0 | 1 => 7", "0 | 1 => 8")
        failed = self.run_check(bad, 3)
        row = next(r for r in failed["functions"] if r["id"] == "scalar.classify")
        obligation = next(o for o in row["obligations"] if o["status"] == "refuted")
        self.assertIn(obligation["args"], [["0"], ["1"]])
        self.assertEqual(obligation["replay"]["mode"], "interpreter_trace")
        self.assertEqual(obligation["replay"]["failure"]["phase"], "ensures")

    def test_strict_selector_lazy_guard_and_contract_replay(self):
        source = """module cases;
@id("cases.check")
fn check(x: i64) -> i64
    requires match x { -1 => false, _ => true, }
    ensures match result { 0 | 1 => true, _ => false, }
{
    match x { 1 if 1 / x == 1 => 1, n if n == 2 => 1, _ => 0, }
}
@id("app.main")
fn main() -> i64 ensures result == 0 { check(0) }
"""
        proved = self.run_check(source, 0)
        self.assertIn("scalar_matches.py", proved["tools"]["review"])
        for bad in (
            source.replace("match x { 1 if", "match 1 / x { 1 if"),
            source.replace("1 if 1 / x", "0 if 1 / x"),
        ):
            failed = self.run_check(bad, 3)
            rows = {r["id"]: r for r in failed["functions"]}
            for name in ("cases.check", "app.main"):
                item = next(
                    o for o in rows[name]["obligations"] if o["status"] == "refuted"
                )
                self.assertEqual(item["replay"]["mode"], "interpreter_trace")
                self.assertEqual(item["replay"]["failure"]["phase"], "body")
                self.assertEqual(item["replay"]["failure"]["function"], "cases.check")
                self.assertEqual(item["args"], [] if name == "app.main" else ["0"])

    def test_selector_call_trace_and_arm_scope(self):
        # The wrapper trace includes the selector's guarantee exactly once.
        # Neither the rejected literal's guard nor its value may divide.
        source = """module dispatch;
@id("dispatch.tag")
fn tag(x: i64) -> i64 ensures result == x { x }
@id("app.main")
fn main() -> i64 ensures result == 99 {
    let offset = 8;
    match tag(0) { 1 if 1 / 0 == 0 => 1 / 0, n if n > 0 => n, n => n + offset, }
}
"""
        report = self.run_check(source, 3)
        main = next(r for r in report["functions"] if r["id"] == "app.main")
        failed = next(o for o in main["obligations"] if o["status"] == "refuted")
        self.assertEqual(failed["phase"], "ensures")
        self.assertEqual(failed["replay"]["mode"], "interpreter_trace")
        self.assertEqual(failed["replay"]["failure"]["stack"], ["app.main"])
        self.assertEqual(
            self.run_check(source.replace("== 99", "== 8"), 0)["status"], "proved"
        )

    def test_scalar_match_inventory_refuses_modified_graphs(self):
        import call_inventory

        self.path.write_text(DIRECT)
        graph = json.loads(
            subprocess.check_output([os.environ["SPX"], "graph", self.path])
        )
        self.assertEqual(graph["schema"], "semaprax.graph.v16")
        with self.assertRaises(ValueError):
            call_inventory.inventory(graph)
        call_inventory.inventory(graph, scalar_matches=True)
        for modify in (
            lambda m, a: a.pop(),
            lambda m, a: a[-1].update(guard=a[1]["guard"]),
            lambda m, a: a[0]["pattern"]["alternatives"][1].update(
                value="9223372036854775808"
            ),
            lambda m, a: a[0]["pattern"]["alternatives"][1].update(
                type={"kind": "primitive", "name": "bool"}
            ),
            lambda m, a: a[0]["pattern"]["alternatives"].append(a[1]["pattern"]),
            lambda m, a: a[1]["pattern"]["binding"].update(
                id=m["scrutinee"]["place"]["root"]
            ),
            lambda m, a: m["scrutinee"]["place"].update(root="$checked-variant.1"),
            lambda m, a: m.update(exhaustive=True),
            lambda m, a: a[1]["guard"].update(kind="unknown"),
        ):
            copy = deepcopy(graph)
            match = next(n for n in copy["nodes"] if n["id"] == "scalar.classify")[
                "body"
            ]["tail"]
            modify(match, match["arms"])
            with self.assertRaises(ValueError):
                call_inventory.inventory(copy, scalar_matches=True)

    def test_scalar_match_recursive_descent_and_replay(self):
        report = self.run_check(RECURSIVE, 0)
        self.assertEqual(report["engine"], "induction")
        down = next(r for r in report["functions"] if r["id"] == "scalar.down")
        self.assertTrue(
            any(
                o["phase"] == "decrease"
                and o["reason"] == "strict descent"
                and o["status"] == "proved"
                for o in down["obligations"]
            )
        )
        failed = self.run_check(RECURSIVE.replace("0 => 0", "0 => 1"), 3)
        down = next(r for r in failed["functions"] if r["id"] == "scalar.down")
        self.assertEqual(down["replay"]["args"], ["0"])
        self.assertEqual(down["replay"]["mode"], "interpreter_trace")
        self.assertEqual(down["replay"]["failure"]["phase"], "ensures")


if __name__ == "__main__":
    unittest.main()
