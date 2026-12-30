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

import induction
from test_body_terms import function, place, binary, integer, boolean, expr
from test_induction_terms import call, summary


def node(body):
    f = summary(function(body), integer(0))
    f["ensures_graph"][0]["id"] = "post"
    return f


class InductionTests(unittest.TestCase):
    def no_replay(self, *_):
        self.fail("unexpected program execution")

    def test_graph_cycle_and_hostile_sites(self):
        f = node(call("g", place("x"), "first"))
        g = node(call("f", place("x"), "other"))
        edges, groups, reach = induction.inventory(
            {"g": g, "f": f, "u": node(integer(0))}
        )
        self.assertEqual(groups, {"f": ["f", "g"], "g": ["f", "g"], "u": ["u"]})
        self.assertEqual(edges["f"], [("first", "g")])
        self.assertEqual(reach["u"], {"u"})
        for key, value in (("id", "first"), ("callee", "absent")):
            with self.assertRaises(ValueError):
                induction.inventory(
                    {"g": node(dict(g["body"], **{key: value})), "f": f}
                )

    def test_bitwise_inventory_keeps_both_edges_and_all_site_identities(self):
        word = "core.num.i64_bit_xor"
        left = call("g", integer(0), "left")
        right = call("f", place("x"), "right")
        body = dict(call(word, left, "word"), args=[left, right])
        nodes = {"f": node(body), "g": node(integer(0))}
        edges, _, reach = induction.inventory(nodes, allow_bitwise=True)
        self.assertEqual(edges["f"], [("left", "g"), ("right", "f")])
        self.assertEqual(reach["f"], {"f", "g"})
        with self.assertRaises(ValueError):
            induction.inventory(nodes)
        for changes in ({"id": "right"}, {"callee": word + ".other"}):
            with self.assertRaises(ValueError):
                induction.inventory(
                    dict(nodes, f=node(dict(body, **changes))), allow_bitwise=True
                )
        with self.assertRaises(ValueError):
            induction.inventory({**nodes, word: node(integer(0))}, allow_bitwise=True)
        nodes["f"]["requires_graph"] = [body]
        with self.assertRaises(ValueError):
            induction.inventory(nodes, allow_bitwise=True)

    def test_bitwise_contract_inventory_preserves_unique_sites(self):
        word = "core.num.i64_bit_and"
        mask = dict(call(word, integer(0), "mask"), args=[place("x"), integer(7)])
        f = node(call("f", place("x"), "step"))
        f["requires_graph"] = [binary(">=", mask, integer(0), "bool")]
        nodes = {"f": f}
        edges, _, _ = induction.inventory(nodes, allow_bitwise=True)
        self.assertEqual(edges, {"f": [("step", "f")]})
        with self.assertRaises(ValueError):
            induction.inventory(nodes)
        mask["id"] = "step"
        with self.assertRaisesRegex(ValueError, "invalid call identity"):
            induction.inventory(nodes, allow_bitwise=True)
        mask["id"] = "mask"
        mask["args"][0] = call("f", place("x"), "hidden")
        with self.assertRaisesRegex(ValueError, "calls in contracts"):
            induction.inventory(nodes, allow_bitwise=True)

    def test_no_descent_is_not_a_program_refutation(self):
        f = node(call("f", place("x")))
        row = induction.solve({"f": f}, self.no_replay)[0]
        self.assertEqual(row["status"], "incomplete")
        self.assertEqual(row["obligations"][-2]["reason"], "rank rejected")
        self.assertEqual(row["obligations"][-1]["status"], "blocked")

    def test_rank_must_be_natural_on_both_sides(self):
        f = node(call("f", binary("-", place("x"), integer(1))))
        f["requires_graph"] = [
            dict(binary(">=", place("x"), integer(0), "bool"), id="p")
        ]
        row = induction.solve({"f": f}, lambda *_: None)[0]
        self.assertEqual(row["status"], "incomplete")
        self.assertEqual(row["obligations"][2]["args"], ["0"])
        f["requires_graph"] = [
            dict(binary("==", place("x"), integer(0), "bool"), id="p")
        ]
        g = node(call("f", integer(0), "edge"))
        f["body"] = call("g", integer(-1), "negative")
        rows = induction.solve({"f": f, "g": g}, self.no_replay)
        self.assertTrue(all(r["status"] == "incomplete" for r in rows))
        self.assertEqual(rows[0]["obligations"][-2]["reason"], "rank rejected")

    def test_spurious_summary_and_missing_guarantees(self):
        f = node(integer(1))
        row = induction.solve({"f": f}, lambda *_: None)[0]
        self.assertEqual(row["status"], "incomplete")
        f["ensures_graph"] = []
        rows = induction.solve(
            {"f": f, "u": node(call("f", integer(0)))}, self.no_replay
        )
        self.assertTrue(all(r["status"] == "incomplete" for r in rows))

    def test_unreachable_and_empty_domains(self):
        unreachable = expr(
            "if",
            "i64",
            condition=boolean(False),
            **{"then": call("f", place("x")), "else": integer(0)},
        )
        f = node(unreachable)
        self.assertEqual(
            induction.solve({"f": f}, self.no_replay)[0]["status"], "proved"
        )
        f["requires_graph"] = [dict(boolean(False), id="never")]
        row = induction.solve({"f": f}, self.no_replay)[0]
        self.assertEqual(row["obligations"][1]["core"], [dict(index=0, clause="never")])
        self.assertEqual(row["status"], "incomplete")
        with patch("induction._check", return_value=("unknown", None)):
            result = induction.solve({"f": f}, self.no_replay)[0]
            self.assertEqual(result["obligations"][0]["reason"], "solver unknown")

    def test_bound_and_contract_call_refusals(self):
        with self.assertRaisesRegex(ValueError, "callable count"):
            induction.inventory({str(i): node(integer(0)) for i in range(33)})
        f = node(integer(0))
        f["ensures_graph"][0]["right"] = call("f", integer(0))
        with self.assertRaisesRegex(ValueError, "contracts"):
            induction.inventory({"f": f})


@unittest.skipUnless(os.environ.get("SPX"), "set SPX to a trusted compiler")
class LiveTests(unittest.TestCase):
    def test_bitwise_standalone_matches_module_and_replays(self):
        source = """module word;
@id("word.mask")
fn mask(n: i64, x: i64) -> i64
    requires n >= 0 && x >= 0
    ensures result == i64_bit_and(x, 255)
{
    if n == 0 { i64_bit_and(x, 255) } else { i64_bit_or(mask(n - 1, x), i64_bit_xor(0, 0)) }
}
@id("app.main")
fn main() -> i64 ensures result == 123 { mask(3, 123) }
"""
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "word.spx"

            def run(command, text, expected):
                path.write_text(text)
                proc = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        Path(__file__).with_name(command),
                        "--source",
                        path,
                        "--compiler",
                        os.environ["SPX"],
                        "--scratch",
                        work,
                    ],
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(
                    proc.returncode, expected, (proc.stderr, proc.stdout[-900:])
                )
                self.assertEqual(proc.stderr, b"")
                return json.loads(proc.stdout)

            standalone = run("prove_induction.py", source, 0)
            module = run("verify_contracts.py", source, 0)
            self.assertEqual(module["engine"], "induction")
            self.assertIn("call_eval.py", standalone["tools"]["review"])
            self.assertEqual(
                standalone["profile"], "checked-scalar-bitwise-lexicographic.v1"
            )
            self.assertEqual(standalone["functions"], module["functions"])
            down = next(r for r in standalone["functions"] if r["id"] == "word.mask")
            self.assertTrue(
                any(o["reason"] == "strict descent" for o in down["obligations"])
            )

            stalled = run(
                "prove_induction.py", source.replace("mask(n - 1, x)", "mask(n, x)"), 4
            )
            down = next(r for r in stalled["functions"] if r["id"] == "word.mask")
            self.assertTrue(
                any(o["reason"] == "rank rejected" for o in down["obligations"])
            )

            bad = source.replace(
                "if n == 0 { i64_bit_and(x, 255) }",
                "if n == 0 { i64_bit_and(x + 9223372036854775807 + 1, 0) }",
            )
            failed = run("prove_induction.py", bad, 3)
            down = next(r for r in failed["functions"] if r["id"] == "word.mask")
            self.assertEqual(down["replay"]["mode"], "interpreter_trace")
            self.assertEqual(down["replay"]["status"]["code"], 1)

    def test_regeneration_rejects_stale_and_truncated_receipts(self):
        command = Path(__file__).with_name("prove_induction.py").resolve()
        fixtures = command.parents[2] / "benchmarks/cross-language-v1/vera/recursion"
        with tempfile.TemporaryDirectory() as work:
            source = Path(work) / "sample.spx"
            original = (fixtures / "bad_step.spx").read_bytes()
            source.write_bytes(original)

            def run(expected, *args):
                r = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        command,
                        "--source",
                        source,
                        "--compiler",
                        os.environ["SPX"],
                        "--scratch",
                        work,
                        *args,
                    ],
                    capture_output=True,
                    timeout=90,
                )
                self.assertEqual(r.returncode, expected, r.stderr)
                if expected == 2:
                    self.assertEqual(r.stdout, b"")
                    self.assertIn(b"refused", r.stderr)
                return r.stdout

            full = run(3)
            doc = json.loads(full)
            fail = doc["functions"][0]["replay"]["failure"]
            self.assertEqual(
                fail["stack"], ["app.main", "lib.down", "lib.down", "lib.down"]
            )
            self.assertEqual(fail["phase"], "requires")
            self.assertEqual(fail["sites"][1], fail["sites"][2])
            saved = Path(work) / "proof.json"
            saved.write_bytes(full)
            compact = run(3, "--verify", saved, "--compact")
            self.assertLess(len(compact), len(full))
            run(2, "--compact", "--max-bytes", str(len(compact) - 1))
            source.write_bytes(original + b"\n")
            run(2, "--verify", saved)
            source.write_bytes(original)
            for stale in (compact, full[:-1], full.replace(b'"solver"', b'"tamper"')):
                saved.write_bytes(stale)
                run(2, "--verify", saved)
            self.assertEqual(source.read_bytes(), original)
