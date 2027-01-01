"""Directional policy, compact evidence and end-to-end arithmetic comparisons."""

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
import refinement as r  # noqa: E402
from test_prove_live import source  # noqa: E402


def queries(**answers):
    defaults = {"shared_input": "sat"}
    defaults.update(answers)
    return [dict(name=name, status=defaults.get(name, "unsat")) for name in r.NAMES]


def policy(**opts):
    return dict(
        {"equivalent": False, "require_unique": False, "same_return": False}, **opts
    )


class Decisions(unittest.TestCase):
    def decision(self, rows, **opts):
        return r.decide([dict(status="proved")] * 2, rows, policy(**opts))

    def test_reverse_direction_and_optional_checks(self):
        for name, option in (
            ("gained_input", "equivalent"),
            ("removed_result", "equivalent"),
            ("after_ambiguous", "require_unique"),
            ("changed_return", "same_return"),
        ):
            rows = queries(**{name: "sat"})
            self.assertEqual(self.decision(rows), ("compatible", []))
            self.assertEqual(
                self.decision(rows, **{option: True}), ("breaking", [name])
            )
        self.assertEqual(
            self.decision(queries(before_ambiguous="sat"), require_unique=True),
            ("compatible", []),
        )

    def test_unknown_and_missing_queries_never_pass(self):
        for name in r.NAMES:
            self.assertEqual(
                self.decision(queries(**{name: "unknown"})), ("incomplete", [])
            )
        for rows in ([], queries()[:-1], queries()[::-1], queries(added_result="ok")):
            with self.assertRaises(ValueError):
                self.decision(rows)
        rows = queries(added_result="sat", lost_input="unknown")
        self.assertEqual(self.decision(rows), ("breaking", ["added_result"]))
        self.assertEqual(
            self.decision(queries(shared_input="unsat")), ("incomplete", [])
        )
        for status in ("incomplete", "refuted"):
            self.assertEqual(
                r.decide([dict(status=status), dict(status="proved")], [], policy()),
                (status, []),
            )

    def test_graph_disagreement_refuses_both_paths(self):
        admitted = dict(admitted=True, actual="7")
        rejected = dict(admitted=False, check=dict(index=0, clause="root.guard"))
        actual = dict(
            kind="returned", evidence=dict(outcome=dict(value="8"), site=None)
        )
        with self.assertRaisesRegex(ValueError, "return drift"):
            r.validate_observation(actual, admitted, "root")
        with self.assertRaisesRegex(ValueError, "guard drift"):
            r.validate_observation(actual, rejected, "root")
        failed = dict(
            kind="requires",
            evidence=dict(site=dict(function="other", index=0, clause="root.guard")),
        )
        with self.assertRaisesRegex(ValueError, "guard drift"):
            r.validate_observation(failed, rejected, "root")

    def test_budget_counts_queries_not_groups_and_requires_full_replay(self):
        rows = queries(added_result="sat", after_ambiguous="sat")
        for q in rows:
            if q["status"] == "sat":
                q.update(
                    arguments=["37"],
                    value=None if q["name"] == "shared_input" else "909",
                    checks={"label": "✅"},
                )
        doc = dict(
            authority="none",
            root="α",
            signature={},
            status="breaking",
            violations=["added_result"],
            queries=rows,
            policy=policy(),
            proofs={},
            observations=[],
        )
        full = r.render(doc)
        brief = json.loads(r.render(doc, 4096, full))
        self.assertEqual(
            brief["witnesses"][0]["names"], ["added_result", "after_ambiguous"]
        )
        for n, omitted in enumerate((3, 1, 0)):
            exact = r.review.encode(
                dict(brief, witnesses=brief["witnesses"][:n], omitted=omitted)
            )
            self.assertEqual(r.render(doc, len(exact)), exact)
            if not n:
                with self.assertRaises(ValueError):
                    r.render(doc, len(exact) - 1)
            else:
                self.assertEqual(
                    len(json.loads(r.render(doc, len(exact) - 1))["witnesses"]), n - 1
                )
        for stale in (full + b" ", r.review.encode(brief), full[:-1]):
            with self.assertRaisesRegex(ValueError, "stale"):
                r.render(doc, 4096, stale)

    def test_standalone_verdict_keeps_unknown_without_witnesses(self):
        rows = queries(
            added_result="sat", lost_input="unknown", changed_return="unknown"
        )
        for row in rows:
            if row["status"] == "sat":
                row.update(
                    arguments=["secret-witness"],
                    value="private-result",
                    checks={"detail": "private"},
                )
        doc = dict(
            schema="semaprax.contract-refinement.v1",
            authority="none",
            profile="pure-bool-i64-calls-bitwise.v1",
            root="sample.root",
            signature={},
            status="breaking",
            violations=["added_result"],
            queries=rows,
            policy=policy(),
            proofs={"before": {"status": "proved"}, "after": {"status": "proved"}},
            observations=[{"private": "do-not-project"}],
        )
        full = r.render(doc)
        wire = r.render(doc, verdict=True)
        expected = dict(
            schema="semaprax.contract-refinement-verdict.v1",
            full=r.review.digest(full),
            authority="none",
            profile=doc["profile"],
            root=doc["root"],
            status="breaking",
            policy=doc["policy"],
            violations=["added_result"],
            proofs={"before": "proved", "after": "proved"},
            unknown=[row["name"] for row in rows if row["status"] == "unknown"],
        )
        self.assertEqual(json.loads(wire), expected)
        self.assertNotIn("scope", json.loads(wire))
        for hidden in (b"secret-witness", b"private-result", b"do-not-project"):
            self.assertNotIn(hidden, wire)
        self.assertEqual(r.render(doc, len(wire), full, verdict=True), wire)
        with self.assertRaises(ValueError):
            r.render(doc, len(wire) - 1, verdict=True)
        with self.assertRaisesRegex(ValueError, "stale"):
            r.render(doc, len(wire), full + b" ", verdict=True)

    @unittest.skipUnless(importlib.util.find_spec("z3"), "local z3-solver required")
    def test_snapshot_and_tool_drift(self):
        with tempfile.TemporaryDirectory() as name:
            path = Path(name).resolve() / "x"
            path.write_bytes(b"input")
            node = dict(
                id="f",
                effects=[],
                persistent=True,
                params=[],
                result=dict(ownership_mode="value"),
                return_type_id="bool",
            )
            snap = (dict(compiler="binary"), None, ({}, {"f": node}, None))

            def corrupt(*_):
                path.write_bytes(b"changed")
                return dict(status="incomplete")

            for drift in ("source", "tool"):
                with (
                    self.subTest(drift=drift),
                    patch.object(r.prove_body, "_snapshot", return_value=snap),
                    patch.object(
                        r,
                        "pins",
                        side_effect=[
                            {"compiler": "binary"},
                            {"compiler": "changed" if drift == "tool" else "binary"},
                        ],
                    ),
                    patch.object(
                        r,
                        "proof",
                        side_effect=corrupt if drift == "source" else None,
                        return_value=dict(status="incomplete"),
                    ),
                ):
                    with self.assertRaisesRegex(ValueError, "drift"):
                        r.generate(path, path, path, "f")


SPX = os.environ.get("SPX")


@unittest.skipUnless(
    SPX and importlib.util.find_spec("z3"), "absolute SPX and local z3-solver required"
)
class Installed(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.work = Path(directory.name).resolve()
        self.old = self.work / "before.spx"
        self.new = self.work / "after.spx"

    def run_pair(self, left, right, code, *extra):
        self.old.write_text(left)
        self.new.write_text(right)
        proc = subprocess.run(
            [
                sys.executable,
                "-B",
                "-I",
                r.__file__,
                "--compiler",
                SPX,
                "--scratch",
                self.work,
                "--before",
                self.old,
                "--after",
                self.new,
                "--root",
                "rates.rate",
                *extra,
            ],
            capture_output=True,
            timeout=60,
        )
        self.assertEqual(proc.returncode, code, proc.stderr or proc.stdout[:300])
        if code == 2:
            self.assertFalse(proc.stdout)
            self.assertTrue(proc.stderr)
            return proc.stderr
        self.assertFalse(proc.stderr)
        return json.loads(proc.stdout)

    def test_interior_permission_and_exact_policy_replay(self):
        old = source(("x >= 0", "x <= 100"), ("result == x + 1",), "x + 1")
        new = old.replace(
            "result == x + 1", "result == x + 1 || (x == 37 && result == 909)"
        )
        doc = self.run_pair(old, new, 3)
        self.assertEqual(doc["violations"], ["added_result"])
        rows = {q["name"]: q for q in doc["queries"]}
        self.assertEqual(rows["changed_return"]["status"], "unsat")
        added = rows["added_result"]
        self.assertEqual((added["arguments"], added["value"]), (["37"], "909"))
        self.assertEqual(added["observation"], rows["after_ambiguous"]["observation"])
        self.assertEqual(
            len(doc["observations"]),
            len({tuple(q["arguments"]) for q in rows.values() if q["status"] == "sat"}),
        )
        for side in ("before", "after"):
            self.assertEqual(added["checks"][side]["actual"], "38")
        self.assertEqual(added["checks"]["before"]["check"]["index"], 0)
        receipt = self.work / "receipt"
        receipt.write_bytes(r.review.encode(doc))
        brief = self.run_pair(old, new, 3, "--verify", receipt, "--max-bytes", "2048")
        self.assertEqual(brief["omitted"], 0)
        self.assertEqual(brief["evidence"], r.review.digest(receipt.read_bytes()))
        self.run_pair(old, new, 2, "--verify", receipt, "--require-unique")
        self.run_pair(old, new + "\n", 2, "--verify", receipt)
        receipt.write_bytes(r.review.encode(brief))
        self.run_pair(old, new, 2, "--verify", receipt, "--max-bytes", "2048")

    def test_reverse_change_equivalence_and_uniqueness(self):
        narrow = source(("x >= 0", "x <= 30"), ("result == x + 1",), "x + 1")
        wide = narrow.replace("== x + 1", ">= x + 1")
        self.assertEqual(
            self.run_pair(wide, narrow, 0, "--require-unique")["status"], "compatible"
        )
        self.assertEqual(
            self.run_pair(wide, narrow, 3, "--equivalent")["violations"],
            ["removed_result"],
        )
        self.assertEqual(
            self.run_pair(wide, wide, 3, "--require-unique")["violations"],
            ["after_ambiguous"],
        )
        self.assertEqual(
            self.run_pair(
                narrow,
                narrow.replace("x + 1", "1 + x"),
                0,
                "--equivalent",
                "--require-unique",
                "--same-return",
            )["status"],
            "compatible",
        )

    def test_observed_change_under_the_same_weak_contract(self):
        old = source((), ("result >= 0",), "0")
        new = source((), ("result >= 0",), "1")
        self.assertEqual(
            self.run_pair(old, new, 0, "--equivalent")["status"], "compatible"
        )
        self.assertEqual(
            self.run_pair(old, new, 3, "--same-return")["violations"],
            ["changed_return"],
        )

    def test_bitwise_masked_range_uniqueness_and_replay(self):
        body = "i64_bit_and(x, 255)"
        exact = source((), ("result == i64_bit_and(x, 255)",), body)
        loose = source((), ("result >= 0", "result <= 255"), body)
        self.assertIn(b"unsupported call target", self.run_pair(exact, exact, 2))
        exact_report = self.run_pair(exact, exact, 0, "--bitwise", "--require-unique")
        self.assertEqual(exact_report["profile"], "pure-bool-i64-bitwise.v1")
        self.assertEqual(exact_report["status"], "compatible")
        report = self.run_pair(exact, loose, 3, "--bitwise", "--require-unique")
        self.assertEqual(report["profile"], "pure-bool-i64-bitwise.v1")
        self.assertEqual(report["violations"], ["added_result", "after_ambiguous"])
        rows = {q["name"]: q for q in report["queries"]}
        self.assertEqual(rows["changed_return"]["status"], "unsat")
        self.assertEqual(
            rows["added_result"]["checks"]["before"]["check"]["status"], "rejected"
        )
        receipt = self.work / "receipt"
        receipt.write_bytes(r.review.encode(report))
        brief = self.run_pair(
            exact,
            loose,
            3,
            "--bitwise",
            "--require-unique",
            "--verify",
            receipt,
            "--max-bytes",
            "2048",
        )
        self.assertEqual(brief["profile"], report["profile"])
        self.assertEqual(brief["evidence"], r.review.digest(receipt.read_bytes()))
        ambiguity = rows["after_ambiguous"]
        self.assertEqual(ambiguity["status"], "sat")
        actual = int(ambiguity["checks"]["after"]["actual"])
        self.assertEqual(actual, int(ambiguity["arguments"][0]) & 255)
        self.assertNotEqual(int(ambiguity["value"]), actual)
        observation = report["observations"][ambiguity["observation"]]
        for side in ("before", "after"):
            self.assertEqual(observation[side]["kind"], "returned")
            self.assertEqual(
                int(observation[side]["evidence"]["outcome"]["value"]), actual
            )

    def test_bitwise_changed_return_and_option_conflicts(self):
        contract = ("result >= 0", "result <= 255")
        old = source((), contract, "i64_bit_and(x, 255)")
        new = source((), contract, "i64_bit_and(i64_bit_xor(x, 1), 255)")
        report = self.run_pair(old, new, 3, "--bitwise", "--same-return")
        self.assertEqual(report["profile"], "pure-bool-i64-bitwise.v1")
        self.assertEqual(report["violations"], ["changed_return"])
        changed = next(q for q in report["queries"] if q["name"] == "changed_return")
        self.assertEqual(changed["status"], "sat")
        x = int(changed["arguments"][0])
        self.assertEqual(int(changed["checks"]["before"]["actual"]), x & 255)
        self.assertEqual(int(changed["checks"]["after"]["actual"]), (x ^ 1) & 255)
        observation = report["observations"][changed["observation"]]
        for side in ("before", "after"):
            self.assertEqual(observation[side]["kind"], "returned")
            self.assertEqual(
                observation[side]["evidence"]["outcome"]["value"],
                changed["checks"][side]["actual"],
            )
        combined = self.run_pair(old, new, 3, "--bitwise", "--calls", "--same-return")
        self.assertEqual(combined["profile"], "pure-bool-i64-calls-bitwise.v1")
        self.run_pair(old, new, 2, "--bitwise", "--source", self.old)

    def test_shift_profile_and_receipt_cannot_be_substituted(self):
        text = source(
            ("x >= 0 && x < 64",),
            ("result == i64_shl(-1, x)",),
            "i64_shl(i64_bit_not(0), x)",
        )
        report = self.run_pair(text, text, 0, "--bitwise", "--require-unique")
        self.assertEqual(report["profile"], "pure-bool-i64-bitwise.v1")
        receipt = self.work / "words"
        receipt.write_bytes(r.review.encode(report))
        self.run_pair(
            text,
            text,
            2,
            "--bitwise",
            "--calls",
            "--require-unique",
            "--verify",
            receipt,
        )

    def test_cycle_in_shift_count_is_still_a_dependency(self):
        text = source((), ("result == 0",), "i64_shl(0, rate(x))")
        doc = self.run_pair(text, text, 4, "--bitwise", "--calls")
        self.assertEqual(doc["status"], "incomplete")
        self.assertEqual(
            doc["snapshots"]["before"]["dependencies"]["cycle"],
            ["rates.rate", "rates.rate"],
        )

    def test_bitwise_calls_shift_signedness_dependency_and_replay(self):
        old = """module rates;
@id("rates.helper")
fn helper(x: i64) -> i64 ensures result == x { x }
@id("rates.rate")
fn rate(x: i64) -> i64 requires x == -1 ensures true { i64_shr(helper(x), 1) }
@id("app.main") fn main() -> i64 { 0 }
"""
        new = old.replace("i64_shr(helper(x), 1)", "i64_ushr(helper(x), 1)")
        self.run_pair(old, new, 2, "--calls", "--same-return")
        report = self.run_pair(old, new, 3, "--bitwise", "--calls", "--same-return")
        self.assertEqual(report["profile"], "pure-bool-i64-calls-bitwise.v1")
        self.assertEqual(report["violations"], ["changed_return"])
        changed = next(q for q in report["queries"] if q["name"] == "changed_return")
        self.assertEqual(changed["arguments"], ["-1"])
        self.assertEqual(changed["checks"]["before"]["actual"], "-1")
        self.assertEqual(changed["checks"]["after"]["actual"], "9223372036854775807")
        for side in ("before", "after"):
            deps = report["snapshots"][side]["dependencies"]
            self.assertEqual(deps["edges"]["rates.rate"], ["rates.helper"])
            self.assertEqual(
                deps["paths"]["rates.helper"], ["rates.rate", "rates.helper"]
            )
            self.assertTrue(
                all(not name.startswith("core.num.") for name in deps["paths"])
            )
        receipt = self.work / "calls-bitwise-receipt"
        receipt.write_bytes(r.review.encode(report))
        brief = self.run_pair(
            old,
            new,
            3,
            "--bitwise",
            "--calls",
            "--same-return",
            "--verify",
            receipt,
            "--max-bytes",
            "2048",
        )
        self.assertEqual(brief["profile"], "pure-bool-i64-calls-bitwise.v1")
        self.assertEqual(brief["evidence"], r.review.digest(receipt.read_bytes()))
        bad = old.replace(
            "ensures result == x { x }", "ensures true { i64_shl(x, 64) }"
        )
        failed = self.run_pair(old, bad, 3, "--bitwise", "--calls")
        self.assertEqual(failed["status"], "refuted")
        replay = next(
            o["replay"]
            for o in failed["proofs"]["after"]["obligations"]
            if o["status"] == "refuted"
        )
        self.assertEqual(replay["mode"], "interpreter_trace")
        self.assertEqual(replay["failure"]["function"], "rates.helper")
        self.assertEqual(replay["status"]["domain_id"], "semaprax.convert.v1")
        self.assertEqual(replay["status"]["code"], 1)

    def test_disjoint_and_guard_sites(self):
        old = source(("x < 0",))
        new = source(("x >= 0",))
        doc = self.run_pair(old, new, 3, "--equivalent")
        self.assertEqual(doc["violations"], ["lost_input", "gained_input"])
        rows = {q["name"]: q for q in doc["queries"]}
        self.assertEqual(rows["shared_input"]["status"], "unsat")
        rejected = doc["observations"][rows["lost_input"]["observation"]]["after"]
        self.assertEqual(rejected["kind"], "requires")
        self.assertEqual(rejected["evidence"]["site"]["index"], 0)

    def test_refuted_empty_missing_and_signature(self):
        good = source()
        bad = source(body="1")
        self.assertEqual(self.run_pair(good, bad, 3)["status"], "refuted")
        for other in (source(("x < 0", "x >= 0")), source(ensures=())):
            brief = self.run_pair(good, other, 4, "--max-bytes=2048")
            self.assertEqual(brief["status"], "incomplete")
            self.assertIn("after", brief["blockers"])
            self.assertEqual(brief["queries"], {})
        self.run_pair(good, good.replace("x: i64", "x: bool"), 2)
        self.run_pair(good, good, 2, "--root=rates.rate")
        self.run_pair(good, good, 2, "--max-bytes=1")

    def test_arithmetic_fault_is_not_a_false_postcondition(self):
        old = source((), ("result == 1 || (result == 0 && 1 / result == 0)",), "1")
        new = source((), ("result == 1 || result == 0",), "1")
        added = self.run_pair(old, new, 3)["queries"][2]
        self.assertEqual(added["value"], "0")
        self.assertEqual(added["checks"]["before"]["check"]["status"], "fault")
        self.assertEqual(added["checks"]["before"]["check"]["code"], 4)
