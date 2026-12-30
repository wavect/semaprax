import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

if importlib.util.find_spec("z3") is None:
    raise unittest.SkipTest("optional z3-solver required")

import call_proof
import prove_calls
from test_body_terms import function, integer, binary, place, boolean
from test_call_terms import call


class ProofTests(unittest.TestCase):
    def checked(self, body=None):
        f = function(body or place("x"))
        f["ensures_graph"] = [
            dict(binary("==", place("x"), place("r"), "bool"), id="post")
        ]
        return f

    def test_unknown_can_only_recover_a_concrete_counterexample(self):
        import z3

        check = call_proof.fails_at_domain_input
        x = z3.BitVec("x", 64)
        b = z3.Bool("b")
        self.assertTrue(check([x < 0, b], [x, b], [str(-(1 << 63)), "true"]))
        self.assertFalse(check([x != 0, x == 0], [x], ["0"]))
        self.assertFalse(check([x == 0, b], [x], ["0"]))
        self.assertFalse(check([z3.Or(x == 0, b)], [x], ["0"]))
        self.assertFalse(check([b], [b], ["false"]))
        for text in ("-0", "00", "true", str(1 << 63), str(-(1 << 63) - 1)):
            self.assertFalse(check([x == x], [x], [text]))
        for candidate, status in [("0", "refuted"), ("1", "incomplete")]:
            f = self.checked(binary("/", integer(1), place("x")))
            with patch.object(
                call_proof,
                "_check",
                side_effect=[("sat", [candidate]), ("unknown", None)],
            ) as solver:
                row = call_proof.prove({"f": f}, "f", reuse_domain=True)
                self.assertEqual(row["status"], status)
                self.assertEqual(solver.call_count, 2)
        with patch.object(
            call_proof,
            "_check",
            side_effect=[("sat", ["0"]), ("unsat", None), ("unknown", None)],
        ):
            row = call_proof.prove(
                {"f": self.checked(integer(1))}, "f", reuse_domain=True
            )
            self.assertEqual(row["obligations"][-1]["status"], "refuted")

    def test_direct_postcondition_retry_preserves_order_and_query(self):
        f = self.checked()
        f["ensures_graph"].append(dict(boolean(False), id="later"))
        for retry, expected in [
            (("unknown", None), ["incomplete", "blocked"]),
            (("unsat", None), ["proved", "refuted"]),
        ]:
            with patch.object(
                call_proof,
                "_check",
                side_effect=[
                    ("sat", ["0"]),
                    ("unsat", None),
                    ("unknown", None),
                    retry,
                    ("sat", ["0"]),
                ],
            ) as solver:
                row = call_proof.prove(
                    {"f": f}, "f", reuse_domain=True, retry_ensures=True
                )
            self.assertEqual([o["status"] for o in row["obligations"][-2:]], expected)
            first, second = solver.call_args_list[2:4]
            self.assertIs(first.args[0], second.args[0])
            self.assertIs(first.args[1], second.args[1])
            self.assertEqual(second.kwargs, {"direct_smt": True})

    def test_direct_body_retry_keeps_the_same_safety_goal(self):
        for retry, expected in [
            (("unknown", None), ["incomplete", "blocked"]),
            (("unsat", None), ["proved", "proved"]),
            (("sat", ["0"]), ["refuted", "blocked"]),
        ]:
            with patch.object(
                call_proof,
                "_check",
                side_effect=[("sat", ["0"]), ("unknown", None), retry, ("unsat", None)],
            ) as solver:
                row = call_proof.prove({"f": self.checked()}, "f", retry_body=True)
            self.assertEqual([o["status"] for o in row["obligations"][1:]], expected)
            first, second = solver.call_args_list[1:3]
            self.assertIs(first.args[0], second.args[0])
            self.assertIs(first.args[1], second.args[1])
            self.assertEqual(second.kwargs, {"direct_smt": True})

    def test_split_body_safety_requires_all_parts(self):
        import z3
        import call_terms
        import body_terms

        f = self.checked()
        f["requires_graph"] = [dict(boolean(True), id="guard")]
        terms = call_terms.lower({"f": f}, "f")
        first, second = z3.Bools("a b")
        goal = z3.And(first, z3.Implies(first, second))

        def lower(ns, key):
            return body_terms.Terms(
                terms.args, terms.pre, (terms.body[0], goal), terms.post
            )

        for last, expected in [
            (("unknown", None), "incomplete"),
            (("sat", ["0"]), "refuted"),
            (("unsat", None), "proved"),
        ]:
            with patch.object(
                call_proof,
                "_check",
                side_effect=[
                    ("unsat", None),
                    ("sat", ["0"]),
                    ("unknown", None),
                    ("unknown", None),
                    ("unsat", None),
                    last,
                    ("unsat", None),
                ],
            ) as solver:
                row = call_proof.prove({"f": f}, "f", lower=lower, retry_body=True)
            self.assertEqual(row["status"], expected)
            whole, _, left, right = solver.call_args_list[2:6]
            for part, term in zip((left, right), goal.children()):
                self.assertEqual(len(part.args[0]), 2)
                self.assertIs(part.args[0][0], whole.args[0][0])
                self.assertTrue(z3.eq(part.args[0][-1], z3.Not(term)))
                self.assertIs(part.args[1], whole.args[1])
                self.assertEqual(part.kwargs, {"direct_smt": True})
            if expected != "proved":
                self.assertEqual(row["obligations"][2]["stopped_at_part"], 1)
                self.assertEqual(row["obligations"][3]["status"], "blocked")

    def test_domain_and_core(self):
        f = self.checked()
        f["requires_graph"] = [
            dict(binary(op, place("x"), integer(v), "bool"), id=str(i))
            for i, (op, v) in enumerate([(">=", 0), ("<", 0), ("<", 10)])
        ]
        result = call_proof.prove({"f": f}, "f")
        self.assertEqual(result["status"], "incomplete")
        obs = result["obligations"]
        self.assertEqual(
            obs[3]["core"], [{"index": i, "clause": str(i)} for i in [0, 1]]
        )
        self.assertEqual([o["status"] for o in obs[4:]], ["blocked", "blocked"])
        for i in [0, 1]:
            g = dict(f, requires_graph=[f["requires_graph"][i]])
            self.assertEqual(call_proof.prove({"f": g}, "f")["status"], "proved")
        with patch("call_proof._check", return_value=("unknown", None)):
            self.assertIsNone(call_proof.core([True], [{"id": "a"}], []))
            self.assertEqual(
                call_proof.prove({"f": f}, "f")["obligations"][0]["reason"],
                "solver unknown",
            )

    def test_callee_precondition_in_predicate(self):
        g = self.checked()
        g["requires_graph"] = [dict(boolean(False), id="never")]
        for phase in ("requires", "ensures"):
            f = self.checked()
            f[phase + "_graph"] = [
                dict(binary("==", call("g", place("x")), integer(0), "bool"), id="p")
            ]
            row = call_proof.prove({"f": f, "g": g}, "f")
            self.assertEqual(
                [o["phase"] for o in row["obligations"] if o["status"] == "refuted"],
                [phase],
            )

    def test_cycle_and_missing_guarantee(self):
        for f in (self.checked(call("f", place("x"))), function(integer(0))):
            self.assertEqual(call_proof.prove({"f": f}, "f")["status"], "incomplete")

    def test_exponential_expansion_is_bounded(self):
        nodes = {"0": self.checked()}
        for i in range(1, 12):
            child = call(str(i - 1), place("x"))
            nodes[str(i)] = self.checked(binary("+", child, child))
        self.assertEqual(call_proof.prove(nodes, "11")["status"], "incomplete")

    def test_template_rollup_and_disconnected_refutation(self):
        rows = [dict(id="f", status="proved"), dict(id="b", status="incomplete")]
        groups, status = prove_calls.summarize(rows, {"t": ["f", "b"], "u": []})
        self.assertEqual(
            (status, [g["status"] for g in groups]), ("incomplete", ["incomplete"] * 2)
        )
        rows.append(dict(id="unused", status="refuted"))
        self.assertEqual(prove_calls.summarize(rows, {"t": ["f"]})[1], "refuted")
        self.assertEqual(
            prove_calls.summarize(rows, {"t": ["b", "unused"]})[0][0]["status"],
            "refuted",
        )


@unittest.skipUnless(os.environ.get("SPX"), "provide SPX for live checked graph tests")
class LiveTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.work = Path(tmp.name)
        self.source = self.work / "program.spx"
        self.path = Path(__file__).resolve().with_name("prove_calls.py")

    def run_cli(self, code, *extra):
        r = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                self.path,
                "--compiler",
                os.environ["SPX"],
                "--source",
                self.source,
                "--scratch",
                self.work,
                *extra,
            ],
            capture_output=True,
            timeout=90,
        )
        self.assertEqual(r.returncode, code, r.stderr)
        if code == 2:
            self.assertEqual(r.stdout, b"")
            self.assertIn(b"refused", r.stderr)
        else:
            self.assertEqual(r.stderr, b"")
        return r.stdout

    def test_nested_trace_and_receipt(self):
        data = b"""module probe;
@id("lib.id") fn keep(x:i64)->i64 requires x >= 0 ensures result == x { x }
@id("lib.twice") fn twice(y:i64)->i64 ensures result == y { keep(keep(y)) }
@id("app.main") fn main()->i64 ensures result == 0 { twice(-1) }
"""
        self.source.write_bytes(data)
        raw = self.run_cli(3)
        doc = json.loads(raw)
        failure = doc["functions"][0]["obligations"][1]["replay"]
        self.assertEqual(
            failure["failure"]["stack"], ["app.main", "lib.twice", "lib.id"]
        )
        self.assertEqual(failure["failure"]["phase"], "requires")
        self.assertEqual(len(failure["failure"]["sites"]), 2)
        self.assertTrue(failure["failure"]["sites"][1].endswith(".arg.0"))
        receipt = self.work / "saved"
        receipt.write_bytes(raw)
        packed = self.run_cli(3, "--verify", receipt, "--compact")
        self.assertEqual(len(json.loads(packed)["functions"]), 3)
        self.assertLess(len(packed), len(raw))
        self.run_cli(2, "--max-bytes", str(len(packed) - 1), "--compact")
        self.source.write_bytes(data + b"\n")
        self.run_cli(2, "--verify", receipt)
        self.source.write_bytes(data)
        receipt.write_bytes(packed)
        self.run_cli(2, "--verify", receipt)
        receipt.write_bytes(raw.replace(b"solver", b"altered"))
        self.run_cli(2, "--verify", receipt)
        self.assertEqual(self.source.read_bytes(), data)

    def test_uninstantiated_template(self):
        self.source.write_bytes(b"""module probe;
@id("lib.id") fn keep<T>(x:T)->T ensures result == x { x }
@id("app.main") fn main()->i64 ensures result == 0 { 0 }
""")
        doc = json.loads(self.run_cli(4))
        self.assertEqual(
            doc["templates"], [dict(id="lib.id", instances=[], status="incomplete")]
        )
