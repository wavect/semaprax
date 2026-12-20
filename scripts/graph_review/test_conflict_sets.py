"""Exhaustive conflict, safe deletion and private projection controls."""

from itertools import product
import json
from pathlib import Path
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from test_prove_live import SPX, Z3, source

if not Z3:
    raise unittest.SkipTest("optional z3-solver required")

import z3  # noqa: E402
import body_proof  # noqa: E402
import body_terms  # noqa: E402
import conflict_sets as cs  # noqa: E402
import review  # noqa: E402


class SearchTests(unittest.TestCase):
    def analyze(self, pre, args=()):
        node = {"requires_graph": [{"id": f"c{i}"} for i in range(len(pre))]}
        with (
            patch.object(
                body_terms, "lower", return_value=SimpleNamespace(pre=pre, args=args)
            ),
            patch.object(
                cs, "projection", return_value=dict(status="proved", failure=None)
            ),
        ):
            return cs.analyze(node)

    def test_independent_conflicts_complete_domain_witnesses(self):
        x, y = z3.Bools("x y")
        t = z3.BoolVal(True)
        report = self.analyze([(v, t) for v in (x, z3.Not(x), y, z3.Not(y), t)], [x, y])
        self.assertEqual(report["conflicts"], [[0, 1], [2, 3]])
        self.assertEqual(report["minimum_deletions"], 2)
        self.assertEqual(
            report["counts"], dict(satisfiable=18, conflicting=14, unsafe=0)
        )
        choices = report["choices"]
        self.assertEqual(
            [c["remove"] for c in choices], [[0, 2], [0, 3], [1, 2], [1, 3]]
        )
        for choice in choices:
            a, b = (x == "true" for x in choice["arguments"])
            self.assertEqual(
                [i for i, v in enumerate((a, not a, b, not b, True)) if not v],
                choice["remove"],
            )

    def test_eight_clauses_and_bound(self):
        args = z3.Bools("a b c d")
        t = z3.BoolVal(True)
        pre = [(v, t) for x in args for v in (x, z3.Not(x))]
        report = self.analyze(pre, args)
        self.assertEqual(
            report["counts"], dict(satisfiable=81, conflicting=175, unsafe=0)
        )
        self.assertEqual(report["conflicts"], [[0, 1], [2, 3], [4, 5], [6, 7]])
        self.assertEqual(
            [c["remove"] for c in report["choices"]],
            [list(c) for c in product((0, 1), (2, 3), (4, 5), (6, 7))],
        )
        self.assertEqual(
            self.analyze(pre + [(t, t)], args), dict(status="inconclusive")
        )

    def test_guard_deletion_unsafe(self):
        # The second requirement is safe only while guarded by the first.
        x = z3.Bool("x")
        report = self.analyze([(x, z3.BoolVal(True)), (z3.Not(x), x)], [x])
        self.assertEqual(report["counts"], dict(satisfiable=2, unsafe=1, conflicting=1))
        self.assertEqual(report["conflicts"], [[0, 1]])
        self.assertEqual([c["remove"] for c in report["choices"]], [[1]])
        self.assertEqual(report["choices"][0]["arguments"], ["true"])

    def test_unknown_or_timeout_produces_no_partial_result(self):
        t, f = z3.BoolVal(True), z3.BoolVal(False)
        pre = [(f, t), (f, t)]
        for answers in (
            [("sat", []), ("unknown", None)],
            [
                ("sat", []),
                ("unsat", None),
                ("unsat", None),
                ("unsat", None),
                ("unknown", None),
            ],
        ):
            with patch.object(body_proof, "_check", side_effect=answers):
                self.assertEqual(self.analyze(pre), dict(status="inconclusive"))
        with patch.object(cs, "SEARCH_SECONDS", 0):
            self.assertEqual(self.analyze(pre), dict(status="inconclusive"))

    def test_independent_concrete_witness_check(self):
        x = z3.BitVec("x", 64)
        terms = SimpleNamespace(args=[x], pre=[(x < 0, x != -2)])
        cs.concrete(terms, [0], ["-1"])
        for invalid in (["0"], ["-2"], ["-01"], [str(-(1 << 63) - 1)], [], ["true"]):
            with self.assertRaises(ValueError):
                cs.concrete(terms, [0], invalid)
        self.assertEqual(
            self.analyze([(z3.BoolVal(False), z3.BoolVal(True))])["choices"][0][
                "arguments"
            ],
            [],
        )

    def test_minimal_across_unsafe_intermediate(self):
        self.assertEqual(
            cs.minimal([(0, 2, 3), (0,), (1, 3), (2, 3)]), [(0,), (1, 3), (2, 3)]
        )


@unittest.skipUnless(SPX and Path(SPX).is_absolute(), "set absolute SPX")
class LiveConflicts(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name).resolve()

    def invoke(self, text, expected, *args):
        path = self.work / "source.spx"
        path.write_text(text)
        result = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                cs.__file__,
                "--compiler",
                SPX,
                "--scratch",
                self.work,
                "--source",
                path,
                "--root",
                "rates.rate",
                *args,
            ],
            capture_output=True,
            timeout=120,
        )
        self.assertEqual(result.returncode, expected, result.stderr)
        self.assertEqual(path.read_text(), text)
        if expected == 2:
            self.assertFalse(result.stdout)
            self.assertIn(b"refused", result.stderr)
            return None
        self.assertFalse(result.stderr)
        report = json.loads(result.stdout)
        self.assertEqual(review.encode(report), result.stdout)
        return report

    def test_overlapping_conflicts_and_postconditions(self):
        text = source(("x >= 0", "x < 0", "x == 0", "x != 42"), body="x")
        report = self.invoke(text, 0)
        analysis = report["analysis"]
        self.assertEqual(analysis["conflicts"], [[0, 1], [1, 2]])
        self.assertEqual(len(set(analysis["clauses"])), 4)
        self.assertEqual(analysis["minimum_deletions"], 1)
        first, second = analysis["choices"]
        self.assertEqual(first["remove"], [1])
        self.assertEqual(first["arguments"], ["0"])
        self.assertEqual(first["projection"], dict(status="proved", failure=None))
        self.assertEqual(second["remove"], [0, 2])
        self.assertLess(int(second["arguments"][0]), 0)
        self.assertEqual(second["projection"]["status"], "refuted")
        self.assertEqual(second["projection"]["failure"]["phase"], "ensures")

    def test_hypothetical_body_error_and_missing_guarantees(self):
        text = source(("x != 0", "x == 0"), ensures=("true",), body="1 / x")
        first, second = self.invoke(text, 0)["analysis"]["choices"]
        self.assertEqual(first["remove"], [0])
        self.assertEqual(first["projection"]["status"], "refuted")
        self.assertEqual(first["projection"]["failure"]["phase"], "body")
        self.assertEqual(first["projection"]["failure"]["args"], ["0"])
        self.assertEqual(second["projection"]["status"], "proved")
        text = source(("false",), ensures=())
        (choice,) = self.invoke(text, 0)["analysis"]["choices"]
        self.assertEqual(choice["projection"], dict(status="incomplete", failure=None))

    def test_replay_boundaries_and_stale(self):
        text = source(("x > 0", "x < 0"))
        report = self.invoke(text, 0)
        raw = review.encode(report)
        receipt = self.work / "receipt.json"
        receipt.write_bytes(raw)
        self.assertEqual(self.invoke(text, 0, "--verify", receipt), report)
        compact = self.invoke(text, 0, "--verify", receipt, "--compact")
        self.assertEqual(compact["full"], review.digest(raw))
        self.assertEqual(len(compact["analysis"]["choices"]), 2)
        budget = len(review.encode(compact))
        self.assertEqual(cs.render(report, True, budget), review.encode(compact))
        self.invoke(text, 2, "--compact", "--max-bytes", str(budget - 1))
        self.invoke(text + "\n", 2, "--verify", receipt)
        report["analysis"]["choices"].pop()
        receipt.write_bytes(review.encode(report))
        self.invoke(text, 2, "--verify", receipt)
        self.invoke("bad", 2)

    def test_satisfiable_unsafe_and_guarded(self):
        self.assertEqual(
            self.invoke(source(), 0)["analysis"], dict(status="satisfiable")
        )
        unsafe = source(("x / x == 2",))
        self.assertEqual(
            self.invoke(unsafe, 4)["analysis"], dict(status="inconclusive")
        )
        guarded = source(("x != 0", "x / x == 2"))
        report = self.invoke(guarded, 0)["analysis"]
        self.assertEqual(report["counts"]["unsafe"], 1)
        self.assertEqual([c["remove"] for c in report["choices"]], [[1]])
