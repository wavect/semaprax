"""Opt-in grouped Copy-variant call, guard and hostile-graph controls."""

import copy
import importlib.util
import os
from pathlib import Path
import tempfile
import unittest

import call_inventory
import verify_contracts as verify

SOURCE = """module group;
@id("group.state")
variant State {
    @id("group.a") A,
    @id("group.b") B,
    @id("group.c") C,
    @id("group.payload") Payload { @id("group.value") value: i64, },
}
@id("group.score")
fn score(state: State, n: i64) -> i64
    ensures result == if n != 0 && n / n > 0 && match state { State::A {} | State::B {} => true, _ => false, } { 10 } else { if n == 7 { 20 } else { 30 } }
{
    match state {
        State::A {} | State::B {} if n != 0 && n / n > 0 => 10,
        _ if n == 7 => 20,
        _ => 30,
    }
}
@id("group.main")
fn main() -> i64 ensures result == 10 { score(State::B {}, 1) }
"""


@unittest.skipUnless(
    os.environ.get("SPX")
    and Path(os.environ["SPX"]).is_absolute()
    and importlib.util.find_spec("z3"),
    "absolute SPX and Z3 required",
)
class LiveVariantGroups(unittest.TestCase):
    def test_grouped_guards_and_nonfirst_alternative_replay(self):
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "input.spx"
            path.write_text(SOURCE)
            report = verify.generate(Path(os.environ["SPX"]), path)
            self.assertEqual(report["engine"], "variant_calls")
            self.assertEqual(report["status"], "proved")
            bad = SOURCE.replace(
                "ensures result == if n != 0 && n / n > 0 && match state { State::A {} | State::B {} => true, _ => false, } { 10 } else { if n == 7 { 20 } else { 30 } }",
                "ensures match state { State::B {} => result == 11, _ => true, }",
            )
            self.assertNotEqual(bad, SOURCE)
            path.write_text(bad)
            broken = verify.generate(Path(os.environ["SPX"]), path)
            row = next(
                item for item in broken["functions"] if item["id"] == "group.score"
            )
            failed = next(
                item for item in row["obligations"] if item["status"] == "refuted"
            )
            self.assertEqual(failed["phase"], "ensures")
            self.assertEqual(failed["args"][0]["case"], "group.b")
            self.assertEqual(failed["replay"]["mode"], "interpreter_wrapper")
            self.assertEqual(failed["replay"]["failure"]["phase"], "ensures")

    def test_grouped_result_allows_a_different_case_until_constrained(self):
        # The body always returns A. A grouped result predicate also admits B,
        # even though its payload is empty and no field can distinguish them.
        choice = (
            SOURCE
            + """
@id("group.pick")
fn pick() -> State
    ensures match result { State::A {} | State::B {} => true, _ => false, }
{ State::A {} }
"""
        )
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "pick.spx"
            path.write_text(choice)
            compiler = Path(os.environ["SPX"])
            weak = verify.generate(compiler, path, unique_result="group.pick")
            decision = weak["uniqueness"]
            self.assertEqual(decision["status"], "ambiguous")
            self.assertEqual(decision["witness"]["actual"]["case"], "group.a")
            self.assertEqual(decision["witness"]["alternative"]["case"], "group.b")
            path.write_text(
                choice.replace(
                    "match result { State::A {} | State::B {} => true",
                    "match result { State::A {} => true",
                )
            )
            strong = verify.generate(compiler, path, unique_result="group.pick")
            self.assertEqual(strong["status"], "proved")
            self.assertEqual(strong["uniqueness"]["status"], "unique")

    def test_grouped_hostile_patterns_refuse(self):
        import call_proof
        import variant_calls

        raw, _ = verify.review.compile_snapshot(
            Path(os.environ["SPX"]), SOURCE.encode()
        )
        graph = verify.review.decode(raw)
        profile = variant_calls.profile(graph)
        original, _ = call_inventory.inventory(graph, variants=True, variant_calls=True)
        for mutation in ("duplicate", "foreign", "payload", "coverage"):
            with self.subTest(mutation=mutation):
                nodes = copy.deepcopy(original)
                arms = nodes["group.score"]["body"]["tail"]["arms"]
                alternatives = arms[0]["pattern"]["alternatives"]
                if mutation == "duplicate":
                    alternatives[1]["case"] = alternatives[0]["case"]
                elif mutation == "foreign":
                    alternatives[1]["case"] = "foreign.case"
                elif mutation == "payload":
                    alternatives[1]["case"] = "group.payload"
                else:
                    arms.pop()
                row = call_proof.prove(nodes, "group.score", lower=profile.lower)
                self.assertEqual(row["status"], "incomplete")
                self.assertTrue(
                    all(ob["status"] == "incomplete" for ob in row["obligations"])
                )
