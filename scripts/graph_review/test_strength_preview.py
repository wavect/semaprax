"""Contract strength is independent of body proof and relation compatibility."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import against
import review
import strength_preview as driver
from test_against import inventory
from test_prove_live import SPX, Z3, source
from test_smt_compare import binary, num, var
from test_strength import boolean


class StrengthSummary(unittest.TestCase):
    def test_partial_inventory_and_missing_alternative_fail_closed(self):
        nodes = inventory("a", "b")
        contracts = against.compare(nodes, nodes, False, False)
        proofs = [dict(id="a", status="proved")]
        preview = dict(contracts=contracts, status="clear", after=dict(rows=proofs))
        with self.assertRaisesRegex(ValueError, "inventory"):
            driver.summarize(preview)
        proofs.append(dict(id="b", status="proved"))
        self.assertEqual(driver.summarize(preview)[0], "review")
        del contracts["rows"][0]["strength_after"]["witnesses"]["ambiguous"]
        with self.assertRaisesRegex(ValueError, "inconsistent"):
            driver.summarize(preview)

    def test_no_vacuous_uniqueness(self):
        nodes = inventory("a", "b")
        nodes["a"]["requires_graph"] = [boolean(False)]
        nodes["b"]["ensures_graph"] = [boolean(False)]
        contracts = against.compare(nodes, nodes, False, False)
        a, b = [driver.assessment(r["strength_after"]) for r in contracts["rows"]]
        self.assertEqual(a, dict(feasibility="empty_domain", uniqueness="unknown"))
        self.assertEqual(b["feasibility"], "infeasible")
        self.assertEqual(b["uniqueness"], "unknown")
        self.assertIn("args", b["empty_result"])
        with patch.object(against, "MAX_WORK", 0):
            row = against.compare(nodes, nodes, False, False)["rows"][0]
        limited = driver.assessment(row["strength_after"])
        self.assertEqual(limited["feasibility"], "unexamined")
        self.assertEqual(limited["uniqueness"], "unknown")


class AffineTests(unittest.TestCase):
    def assess(self, expression, op="==", lo=0, hi=10, *, extra=(), budget=None):
        probe = inventory("f")["f"]
        probe["requires_graph"] = [
            binary(">=", var("p"), num(lo), "bool"),
            binary("<=", var("p"), num(hi), "bool"),
            *extra,
        ]
        probe["ensures_graph"] = [binary(op, var("r"), expression, "bool")]
        fallback = driver.AffineStrength()
        if budget is not None:
            fallback.remaining = budget
        ordinary = dict(feasibility="unsupported", uniqueness="unknown")
        return fallback.assess(probe, ordinary)

    def test_exact_domain_and_checked_intermediates(self):
        x = var("p")
        twice = binary("*", num(2), x, "i64")
        expr = binary("-", twice, num(3), "i64")
        excluded = binary("!=", x, num(0), "bool")
        row = self.assess(expr, ">=", extra=[excluded])
        self.assertEqual(row["affine_inputs"], 10)
        self.assertEqual(row["alternatives"], dict(args=[1], results=[-1, 0]))
        self.assertEqual(self.assess(expr)["uniqueness"], "unique")

        # x=0 has two answers, but a later overflow invalidates that witness.
        high = against.order.HI
        bound = binary("+", x, num(high - 1), "i64")
        canceled = binary("-", bound, num(high - 1), "i64")
        for term in (bound, canceled):
            row = self.assess(term, ">=")
            self.assertEqual(row["uniqueness"], "unknown")
            self.assertNotIn("alternatives", row)
            self.assertIn("overflow", row["reason"])

    def test_singleton_endpoints_and_nonvacuity(self):
        expr = binary("+", var("p"), num(0), "i64")
        for op, end in [(">=", against.order.HI), ("<=", against.order.LO)]:
            row = self.assess(expr, op, end, end)
            self.assertEqual(row["uniqueness"], "unique")
            self.assertEqual(row["affine_inputs"], 1)
        empty = self.assess(expr, lo=1, hi=0)
        self.assertEqual(empty, dict(feasibility="empty_domain", uniqueness="unknown"))
        self.assertEqual(self.assess(expr, hi=4095)["affine_inputs"], 4096)
        for row in [
            self.assess(expr, hi=4096),
            self.assess(expr, budget=0),
            self.assess(binary("*", var("p"), var("p"), "i64")),
            self.assess(binary("+", var("p"), var("r"), "i64")),
            self.assess(binary("/", var("p"), num(0), "i64")),
        ]:
            self.assertEqual(row["uniqueness"], "unknown")
            self.assertNotIn("alternatives", row)


@unittest.skipUnless(SPX and Z3, "set absolute SPX and install z3-solver")
class LiveStrengthPreview(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()

    def invoke(self, before, after, code, *options):
        old, edit = self.root / "old.spx", self.root / "new.spx"
        old.write_bytes(before.encode())
        edit.write_bytes(after.encode())
        proc = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                Path(driver.__file__).resolve(),
                "--compiler",
                SPX,
                "--scratch",
                self.root,
                "--before",
                old,
                "--after",
                edit,
                *options,
            ],
            capture_output=True,
            timeout=120,
        )
        self.assertEqual(proc.returncode, code, proc.stderr)
        self.assertEqual(old.read_bytes(), before.encode())
        self.assertEqual(edit.read_bytes(), after.encode())
        if code == 2:
            self.assertFalse(proc.stdout)
            self.assertIn(b"refused", proc.stderr)
            return proc.stderr
        self.assertFalse(proc.stderr)
        self.assertEqual(review.encode(json.loads(proc.stdout)), proc.stdout)
        return proc.stdout

    def test_two_proved_bodies_one_weak_contract_and_exact_replay(self):
        a = source(ensures=("result >= 0",))
        b = source(ensures=("result >= 0",), body="1")
        raw = self.invoke(a, b, 4)
        report = json.loads(raw)
        self.assertEqual(report["preview"]["status"], "clear")
        self.assertEqual(report["status"], "review")
        prior = self.root / "full.json"
        prior.write_bytes(raw)
        brief = self.invoke(
            a, b, 4, "--compact", "--verify", prior, "--max-bytes", "2048"
        )
        view = json.loads(brief)
        self.assertEqual(view["full"], review.digest(raw))
        self.assertEqual(view["proofs"], ["proved", "proved"])
        self.assertEqual(view["ordinary"], "clear")
        self.assertEqual(view["status"], "review")
        self.assertEqual(view["contracts"], "compatible")
        self.assertEqual(view["rows"], report["rows"])
        main, rate = view["rows"]
        self.assertEqual((main["id"], rate["id"]), ("app.main", "rates.rate"))
        self.assertEqual(main["after"]["uniqueness"], "unique")
        self.assertEqual(rate["permitted_results_on_shared"], "equal")
        self.assertEqual(rate["before"], rate["after"])
        self.assertEqual(rate["after"]["feasibility"], "feasible")
        self.assertEqual(rate["after"]["uniqueness"], "ambiguous")
        alternatives = rate["after"]["alternatives"]
        self.assertEqual(len(alternatives["args"]), 1)
        self.assertEqual(alternatives["results"], [0, 1])
        for compact, data in [(False, raw), (True, brief)]:
            extra = ["--compact"] if compact else []
            self.assertEqual(driver.render(report, compact, len(data)), data)
            self.assertIn(
                b"response limit",
                self.invoke(a, b, 2, *extra, "--max-bytes", str(len(data) - 1)),
            )

        for old, new, stale in [
            (a + "\n", b, raw),
            (a, b + "\n", raw),
            (a, b, raw + b" "),
            (a, b, brief),
        ]:
            prior.write_bytes(stale)
            self.assertIn(
                b"stale receipt",
                self.invoke(old, new, 2, "--verify", prior, "--compact"),
            )

    def test_weakening_and_failed_body_are_sticky(self):
        strong = source()
        weak = source(ensures=("result >= 0",), body="1")
        view = json.loads(self.invoke(strong, weak, 3, "--compact"))
        self.assertEqual(view["proofs"], ["proved", "proved"])
        self.assertEqual(view["ordinary"], "refuted")
        self.assertEqual(view["contracts"], "breaking")
        rate = view["rows"][1]
        self.assertEqual(rate["after"]["uniqueness"], "ambiguous")
        self.assertEqual(rate["permitted_results_on_shared"], "wider")
        self.assertGreater(rate["added_result"]["result"], 0)

        bad = source(ensures=("result >= 0",), body="-1")
        view = json.loads(self.invoke(weak, bad, 3, "--compact"))
        self.assertEqual(view["proofs"], ["proved", "refuted"])
        self.assertEqual(view["contracts"], "compatible")
        self.assertEqual(view["status"], "refuted")
        self.assertEqual(view["counts"]["lost"], 1)

    def test_bounded_affine_results_keep_the_ordinary_comparison_open(self):
        constraints = ("x >= 0 && x <= 10",)
        strong = source(constraints, ("result == x + 0",), "x")
        weak = source(constraints, ("result >= x + 0",), "x")
        view = json.loads(self.invoke(strong, weak, 4, "--compact"))
        self.assertEqual(view["proofs"], ["proved", "proved"])
        self.assertEqual(view["ordinary"], "review")
        self.assertEqual(view["contracts"], "inconclusive")
        rate = view["rows"][1]
        self.assertEqual(rate["before"]["uniqueness"], "unique")
        self.assertEqual(rate["after"]["uniqueness"], "ambiguous")
        self.assertEqual(rate["after"]["affine_inputs"], 11)
        self.assertEqual(rate["after"]["alternatives"], dict(args=[0], results=[0, 1]))

        bad = source(constraints, ("result == x + 1",), "x")
        view = json.loads(self.invoke(strong, bad, 3, "--compact"))
        self.assertEqual(view["ordinary"], "refuted")
        self.assertEqual(view["rows"][1]["proof"], "refuted")
        self.assertEqual(view["rows"][1]["after"]["uniqueness"], "unique")

    def test_unique_unsupported_infeasible_and_invalid(self):
        for candidate, code, proof, feasibility, uniqueness in [
            (source(), 0, "proved", "feasible", "unique"),
            (
                source(ensures=("result == x + 0",), body="x"),
                4,
                "proved",
                "unsupported",
                "unknown",
            ),
            (
                source(ensures=("result == 0", "result == 1")),
                3,
                "refuted",
                "infeasible",
                "unknown",
            ),
            (
                source(requires=("x > 0", "x < 0")),
                4,
                "incomplete",
                "empty_domain",
                "unknown",
            ),
        ]:
            with self.subTest(feasibility=feasibility):
                view = json.loads(self.invoke(candidate, candidate, code, "--compact"))
                rate = view["rows"][1]
                self.assertEqual(rate["proof"], proof)
                self.assertEqual(rate["after"]["feasibility"], feasibility)
                self.assertEqual(rate["after"]["uniqueness"], uniqueness)
        self.invoke(source(), "invalid", 2)


if __name__ == "__main__":
    unittest.main()
