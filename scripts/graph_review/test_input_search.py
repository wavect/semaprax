"""Guarded division and the Gregorian rule after an inconclusive solver query."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))

if importlib.util.find_spec("z3") is None:
    raise unittest.SkipTest("optional z3-solver required")

import z3  # noqa: E402
import call_proof  # noqa: E402
from test_body_terms import binary, function, integer, place  # noqa: E402

HERE = Path(__file__).resolve().parent
CALENDAR = (
    HERE.parents[1] / "benchmarks/cross-language-v1/ailang/calendar/calendar.spx"
)
RULE = "y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)"
EXACT = (
    "(parts != 1 || result == 100) && (parts != 2 || result == 50) && "
    "(parts != 3 || result == 33) && (parts != 4 || result == 25)"
)
SHARE = """module division;
@id("division.share")
fn share(parts: i64) -> i64
    requires parts >= %s && parts <= 4
    ensures %s
{ 100 / parts }
@id("app.main")
fn main() -> i64
    ensures result == 0
{ 0 }
"""


def both(op, *items):
    result = items[0]
    for item in items[1:]:
        result = binary(op, result, item, "bool")
    return result


def compare(op, left, right):
    return binary(op, left, integer(right), "bool")


def share(low, high, results, dividend=100):
    f = function(binary("/", integer(dividend), place("x")))
    f["requires_graph"] = [
        dict(
            both("&&", compare(">=", place("x"), low), compare("<=", place("x"), high)),
            id="range",
        )
    ]
    cases = [
        both("||", compare("!=", place("x"), n), compare("==", place("r"), value))
        for n, value in results.items()
    ]
    f["ensures_graph"] = [dict(both("&&", *cases), id="exact")]
    return f


class SearchTests(unittest.TestCase):
    RESULTS = {1: 100, 2: 50, 3: 33, 4: 25}

    def prove(self, f, *answers):
        """Supply solver answers, so only the evaluation fallback is measured."""
        with patch.object(call_proof, "_check", side_effect=answers) as solver:
            row = call_proof.prove({"f": f}, "f", evaluate_inputs=True)
        self.assertEqual(solver.call_count, len(answers))
        return row

    def test_guarded_division_checks_every_input(self):
        answers = [("unsat", None), ("sat", ["1"]), ("unknown", None), ("unknown", None)]
        row = self.prove(share(1, 4, self.RESULTS), *answers)
        self.assertEqual(row["status"], "proved")
        self.assertEqual([o.get("inputs_checked") for o in row["obligations"][2:]], [4, 4])
        row = self.prove(share(1, 4, {**self.RESULTS, 3: 34}), *answers)
        self.assertEqual(row["status"], "refuted")
        self.assertEqual(row["obligations"][-1]["args"], ["3"])

    def test_zero_divisor_and_signed_overflow_are_not_proved(self):
        for f, witness in (
            (share(0, 4, self.RESULTS), "0"),
            (share(-1, -1, {-1: 0}, call_proof.I64_MIN), "-1"),
        ):
            row = self.prove(f, ("unsat", None), ("sat", ["1"]), ("unknown", None))
            self.assertEqual(row["status"], "refuted")
            self.assertEqual(row["obligations"][2]["args"], [witness])
            self.assertEqual(row["obligations"][3]["status"], "blocked")

    def test_century_candidate_refutes_but_never_proves(self):
        y = z3.BitVec("x0", 64)

        def divides(n):
            return z3.SRem(y, n) == 0

        exact = z3.And(divides(4), z3.Or(z3.Not(divides(100)), divides(400)))
        spec = z3.Or(z3.And(divides(4), z3.Not(divides(100))), divides(400))
        state, witness, _ = call_proof.search_inputs([], [divides(4) != spec], [y])
        self.assertEqual((state, witness), ("sat", ["100"]))
        state, witness, checked = call_proof.search_inputs([], [exact != spec], [y])
        self.assertEqual((state, witness), ("unknown", None))
        self.assertGreater(checked, 0)

    def test_partial_or_open_searches_stay_unknown(self):
        x, other = z3.BitVecs("x0 x1", 64)
        search = call_proof.search_inputs
        limit = call_proof.MAX_FINITE_INPUTS
        for high, expected in ((limit - 1, "unsat"), (limit, "unknown")):
            inside = [z3.And(x >= 0, x <= high)]
            self.assertEqual(search(inside, [*inside, x < 0], [x])[0], expected)
        # A bound under a disjunction does not restrict the whole domain.
        loose = [z3.Or(z3.And(x >= 0, x <= 3), x == 7919)]
        self.assertIsNone(call_proof.finite_inputs(loose, [x]))
        self.assertIsNone(call_proof.finite_inputs([x > 3, x < 2], [x]))
        # An undeclared variable leaves the query open.
        point = [x == 1]
        self.assertEqual(search(point, [x == 2], [x])[0], "unknown")
        self.assertEqual(search(point, [*point, other == 1], [x])[0], "unknown")
        with patch.object(call_proof, "MAX_CANDIDATES", 2):
            self.assertEqual(search([], [x == 100], [x]), ("unknown", None, 2))


@unittest.skipUnless(os.environ.get("SPX"), "provide SPX for live checked graph tests")
class LiveTests(unittest.TestCase):
    def verify(self, text, code):
        with tempfile.TemporaryDirectory() as name:
            work = Path(name).resolve()
            source = work / "program.spx"
            source.write_text(text)
            command = [sys.executable, "-I", "-B", HERE / "verify_contracts.py"]
            command += ["--compiler", os.environ["SPX"], "--scratch", work]
            command += ["--source", source]
            first = subprocess.run(command, capture_output=True, timeout=180)
            self.assertEqual((first.returncode, first.stderr), (code, b""))
            receipt = work / "receipt.json"
            receipt.write_bytes(first.stdout)
            again = subprocess.run(
                [*command, "--verify", receipt], capture_output=True, timeout=180
            )
            self.assertEqual((again.returncode, again.stdout), (code, first.stdout))
        return {row["id"]: row for row in json.loads(first.stdout)["functions"]}

    def failure(self, row):
        self.assertEqual(row["status"], "refuted")
        (item,) = [o for o in row["obligations"] if o["status"] == "refuted"]
        self.assertEqual(item["replay"]["mode"], "interpreter_trace")
        return item

    def test_guarded_division(self):
        self.verify(SHARE % (1, EXACT), 0)
        rows = self.verify(SHARE % (0, "result >= 0"), 3)
        item = self.failure(rows["division.share"])
        self.assertEqual((item["phase"], item["args"]), ("body", ["0"]))
        self.assertEqual(item["replay"]["status"]["domain_id"], "semaprax.arithmetic.v1")
        rows = self.verify(SHARE % (1, EXACT.replace("33", "34")), 3)
        self.assertEqual(self.failure(rows["division.share"])["args"], ["3"])

    def test_century_rule_and_caller(self):
        text = CALENDAR.read_text().replace(
            "fn main() -> i64\n", "fn main() -> i64\n    ensures result == 28\n"
        )
        self.assertEqual(text.count(RULE), 1)
        self.verify(text, 0)
        rows = self.verify(text.replace(RULE, "y % 4 == 0"), 3)
        for name in ("date.leap", "date.days"):
            item = self.failure(rows[name])
            year = int(item["args"][-1])
            self.assertEqual(year % 100, 0)
            self.assertNotEqual(year % 400, 0)
            self.assertEqual(
                item["replay"]["status"]["domain_id"], "semaprax.contract.v1"
            )
            self.assertEqual(item["replay"]["failure"]["function"], "date.leap")
        self.assertEqual(self.failure(rows["date.days"])["args"][0], "2")


if __name__ == "__main__":
    unittest.main()
