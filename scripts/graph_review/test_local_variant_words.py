"""Opt-in live proofs combining local Copy variants and word operations."""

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
    @id("choice.some") Some { @id("choice.value") value: i64, },
    @id("choice.none") None,
}
@id("choice.mask")
fn mask(x: i64) -> i64 ensures result == i64_bit_and(x, 255) { i64_bit_and(x, 255) }
@id("choice.step")
fn step(x: i64) -> i64 ensures result == i64_bit_and(x, 255) {
    let item = if x == 0 { Choice::None {} } else { Choice::Some { value: i64_bit_and(mask(x), 255) } };
    match item {
        Choice::None {} if i64_shl(1, if x == 0 { 0 } else { 64 }) == 1 => 0,
        Choice::None {} => 0,
        Choice::Some { value: n } => n,
    }
}
@id("app.main")
fn main() -> i64 ensures result == 5 { step(5) }
"""


@unittest.skipUnless(
    os.environ.get("SPX") and importlib.util.find_spec("z3"), "SPX and Z3 required"
)
class LiveLocalVariantWords(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.path = Path(work.name).resolve() / "local-words.spx"
        self.compiler = Path(os.environ["SPX"])

    def generate(self, source):
        self.path.write_text(source)
        return verify.generate(self.compiler, self.path)

    def test_local_variant_lazy_guard_and_nested_helper(self):
        report = self.generate(SOURCE)
        self.assertEqual(report["status"], "proved")
        rows = {r["id"]: r for r in report["functions"]}
        self.assertEqual(rows["choice.step"]["dependencies"], ["choice.mask"])
        self.assertEqual(rows["app.main"]["dependencies"], ["choice.step"])
        self.assertTrue(all(row["status"] == "proved" for row in rows.values()))

    def test_local_variant_discarded_payload_still_checks_shift(self):
        bad = SOURCE.replace(
            "value: i64_bit_and(mask(x), 255)", "value: i64_shl(mask(x), 64)"
        )
        bad = bad.replace(
            "match item {\n        Choice::None {} if i64_shl(1, if x == 0 { 0 } else { 64 }) == 1 => 0,\n        Choice::None {} => 0,\n        Choice::Some { value: n } => n,\n    }",
            "match item { _ => 0, }",
        ).replace(
            "fn step(x: i64) -> i64 ensures result == i64_bit_and(x, 255)",
            "fn step(x: i64) -> i64 ensures result == 0",
        )
        bad = bad.replace(
            "ensures result == 5 { step(5) }", "ensures result == 0 { step(5) }"
        )
        self.assertNotEqual(bad, SOURCE)
        report = self.generate(bad)
        self.assertEqual(report["status"], "refuted")
        row = next(r for r in report["functions"] if r["id"] == "choice.step")
        failure = next(o for o in row["obligations"] if o["status"] == "refuted")
        self.assertEqual(failure["replay"]["mode"], "interpreter_trace")
        self.assertEqual(
            failure["replay"]["status"]["domain_id"], "semaprax.convert.v1"
        )
        self.assertEqual(failure["replay"]["status"]["code"], 1)

    def test_local_variant_inventory_rejects_malformed_word_operand(self):
        raw, _ = verify.review.compile_snapshot(self.compiler, SOURCE.encode())
        graph = verify.review.decode(raw)
        call_inventory.inventory(graph, variants=True, allow_bitwise=True)

        def find_shift(value):
            if isinstance(value, dict):
                if (
                    value.get("kind") == "call"
                    and value.get("callee") == "core.num.i64_shl"
                ):
                    return value
                for child in value.values():
                    found = find_shift(child)
                    if found is not None:
                        return found
            if isinstance(value, list):
                for child in value:
                    found = find_shift(child)
                    if found is not None:
                        return found
            return None

        for mutate in (
            lambda call: call["args"].pop(),
            lambda call: call["args"][0].update(type_id="bool"),
        ):
            broken = copy.deepcopy(graph)
            shift = find_shift(broken)
            self.assertIsNotNone(shift)
            mutate(shift)
            with self.assertRaises(ValueError):
                call_inventory.inventory(broken, variants=True, allow_bitwise=True)


if __name__ == "__main__":
    unittest.main()
