"""Opt-in live proofs of grouped local Copy-variant matches."""

import copy
import importlib.util
import os
from pathlib import Path
import tempfile
import unittest

import call_inventory
import verify_contracts as verify

SOURCE = """module choice;
@id("choice.type")
variant Choice {
    @id("choice.a") A,
    @id("choice.b") B,
    @id("choice.c") C,
}
@id("choice.choose")
fn choose(n: i64) -> i64
    requires n >= 0 && n <= 3
    ensures result == if n == 1 { 20 } else { if n == 0 { 10 } else { 30 } }
{
    let item = if n == 0 { Choice::A {} } else { if n == 1 { Choice::B {} } else { Choice::C {} } };
    match item {
        Choice::A {} | Choice::B {} if n > 0 => 20,
        Choice::A {} | Choice::B {} => 10,
        Choice::C {} if 1 / n > 0 => 30,
        Choice::C {} => 30,
    }
}
@id("app.main")
fn main() -> i64 ensures result == 10 { choose(0) }
"""


@unittest.skipUnless(
    os.environ.get("SPX") and importlib.util.find_spec("z3"), "SPX and Z3 required"
)
class LiveLocalVariantGroups(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.path = Path(work.name).resolve() / "local-groups.spx"
        self.compiler = Path(os.environ["SPX"])

    def generate(self, source):
        self.path.write_text(source)
        return verify.generate(self.compiler, self.path)

    def test_grouped_guards_and_lazy_fault_replay(self):
        report = self.generate(SOURCE)
        self.assertEqual(report["status"], "proved")
        self.assertTrue(all(row["status"] == "proved" for row in report["functions"]))
        # n=0 reaches A, so the C-only guard must not divide by zero.
        bad = SOURCE.replace(
            "Choice::A {} | Choice::B {} => 10", "Choice::A {} | Choice::B {} => 11"
        )
        report = self.generate(bad)
        self.assertEqual(report["status"], "refuted")
        row = next(r for r in report["functions"] if r["id"] == "choice.choose")
        failure = next(o for o in row["obligations"] if o["status"] == "refuted")
        self.assertEqual(failure["args"], ["0"])
        self.assertEqual(failure["replay"]["mode"], "interpreter_trace")
        self.assertEqual(failure["replay"]["failure"]["phase"], "ensures")

        fault = SOURCE.replace("1 / n > 0", "1 / (n - n) > 0")
        report = self.generate(fault)
        self.assertEqual(report["status"], "refuted")
        row = next(r for r in report["functions"] if r["id"] == "choice.choose")
        failure = next(o for o in row["obligations"] if o["status"] == "refuted")
        self.assertIn(failure["args"], [["2"], ["3"]])
        self.assertEqual(failure["replay"]["mode"], "interpreter_trace")
        self.assertEqual(failure["replay"]["status"]["code"], 4)

    def test_grouped_graph_inventory_refuses_bad_alternatives_and_missing_coverage(
        self,
    ):
        raw, _ = verify.review.compile_snapshot(self.compiler, SOURCE.encode())
        graph = verify.review.decode(raw)
        call_inventory.inventory(graph, variants=True)

        def arms(document):
            node = next(n for n in document["nodes"] if n.get("id") == "choice.choose")
            return node["body"]["tail"]["arms"]

        missing = copy.deepcopy(graph)
        arms(missing).pop()  # A guarded C case does not establish coverage.
        one = copy.deepcopy(graph)
        arms(one)[0]["pattern"]["alternatives"].pop()
        duplicate = copy.deepcopy(graph)
        alternatives = arms(duplicate)[0]["pattern"]["alternatives"]
        alternatives[1] = copy.deepcopy(alternatives[0])
        foreign = copy.deepcopy(graph)
        arms(foreign)[0]["pattern"]["alternatives"][1]["variant"] = "other.type"
        payload = copy.deepcopy(graph)
        arms(payload)[0]["pattern"]["alternatives"][1]["fields"] = [{"field": "x"}]
        for document in (missing, one, duplicate, foreign, payload):
            with self.subTest(document=document), self.assertRaises(ValueError):
                call_inventory.inventory(document, variants=True)


if __name__ == "__main__":
    unittest.main()
