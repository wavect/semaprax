"""Opt-in structured variant proof and word-intrinsic replay controls."""

import importlib.util
import os
from pathlib import Path
import tempfile
import unittest

import verify_contracts as verify

SOURCE = """module choice;
@id("choice.type")
variant Choice {
    @id("choice.some") Some { @id("choice.value") value: i64, },
    @id("choice.none") None,
}
@id("choice.mask")
fn mask(v: i64) -> i64 ensures result == i64_bit_and(v, 255) { i64_bit_and(v, 255) }
@id("choice.make")
fn make(v: i64) -> Choice
    ensures match result { Choice::Some { value: x } => x == mask(v), Choice::None {} => false, }
{
    Choice::Some { value: mask(v) }
}
@id("choice.step")
fn step(choice: Choice, shift: i64) -> i64
    ensures match choice { Choice::Some { value: v } => result == v, Choice::None {} => result == 0, }
{
    match choice {
        Choice::Some { value: v } if shift >= 0 && shift < 64 && i64_shl(1, shift) != 0 => v,
        Choice::Some { value: v } => v,
        Choice::None {} => 0,
    }
}
@id("choice.main")
fn main() -> i64 ensures result == 5 { step(make(5), 1) }
"""


@unittest.skipUnless(
    os.environ.get("SPX")
    and Path(os.environ["SPX"]).is_absolute()
    and importlib.util.find_spec("z3"),
    "absolute SPX and Z3 required",
)
class LiveVariantWordCalls(unittest.TestCase):
    def test_recursive_variant_words_refused_before_expansion(self):
        countdown = Path(__file__).with_name("variant-recursion.spx").read_text()
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "clock.spx"
            path.write_text(
                countdown.replace("count: n - 1", "count: i64_bit_and(n - 1, 7)")
            )
            with self.assertRaisesRegex(ValueError, "acyclic monomorphic variant word"):
                verify.generate(Path(os.environ["SPX"]), path)

    def test_variant_words_lazy_guard_and_helper_dependencies(self):
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "input.spx"
            path.write_text(SOURCE)
            report = verify.generate(Path(os.environ["SPX"]), path)
            self.assertEqual(report["status"], "proved")
            rows = {row["id"]: row for row in report["functions"]}
            self.assertIn("choice.mask", rows["choice.make"]["dependencies"])
            self.assertEqual(
                rows["choice.main"]["dependencies"], ["choice.make", "choice.step"]
            )
            self.assertTrue(
                all(
                    not dep.startswith("core.num.")
                    for row in rows.values()
                    for dep in row["dependencies"]
                )
            )

    def test_variant_words_wrong_result_and_invalid_shift_replay(self):
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "input.spx"
            for text, phase, domain, code in (
                (
                    SOURCE.replace(
                        "i64_shl(1, shift) != 0 => v,", "i64_shl(1, shift) != 0 => 0,"
                    ),
                    "ensures",
                    "semaprax.contract.v1",
                    2,
                ),
                (
                    SOURCE.replace("shift >= 0 && shift < 64 && ", ""),
                    "body",
                    "semaprax.convert.v1",
                    1,
                ),
            ):
                with self.subTest(domain=domain):
                    self.assertNotEqual(text, SOURCE)
                    path.write_text(text)
                    report = verify.generate(Path(os.environ["SPX"]), path)
                    row = next(
                        item
                        for item in report["functions"]
                        if item["id"] == "choice.step"
                    )
                    failure = next(
                        item
                        for item in row["obligations"]
                        if item["status"] == "refuted"
                    )
                    self.assertEqual(failure["phase"], phase)
                    self.assertEqual(failure["args"][0]["case"], "choice.some")
                    self.assertEqual(failure["replay"]["mode"], "interpreter_wrapper")
                    self.assertEqual(failure["replay"]["status"]["domain_id"], domain)
                    self.assertEqual(failure["replay"]["status"]["code"], code)
