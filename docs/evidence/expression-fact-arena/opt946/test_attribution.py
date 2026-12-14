"""Offline corruption controls for the sparse-arena event comparison."""
from pathlib import Path
import tempfile
import unittest

from attribution import FIXTURES, HERE, compare, summarize
from scope import check_invocations


class EventTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.arena = Path("src/cleanup_plan/replay/expression_facts/arena.rs")
        path = self.root / self.arena
        path.with_suffix("").mkdir(parents=True)
        path.write_text("capacity.arena_reserve_array::<Self>(1)?;\n"
                        "capacity.arena_reserve_array::<Node>(target)?;\n"
                        "capacity.arena_reserve_array::<u8>(Self::SPARSE_NODE_BYTES)?;\n")
        path.with_suffix("").joinpath("invocation.rs").write_text("")

    def events(self, variant):
        for name, suffix in FIXTURES.items():
            def invoice(build):
                return check_invocations((HERE / f"scope-{build}{suffix}.txt").read_text())

            total = invoice(variant)
            yield f"BEGIN {name}"
            yield f"ARRAY {self.arena} 1 1 136 example::arena::Arena<'_>"
            yield "DEBIT 14 lookup"
            if variant == "candidate":
                # One synthetic sparse charge balances this fixture's measured delta.
                extra = total - invoice("baseline") + 120 - 56
                yield f"ARRAY {self.arena} 3 {extra} 1 u8"
            width = 56 if variant == "candidate" else 120
            yield f"ARRAY {self.arena} 2 1 {width} example::arena::Node"
            yield "SLOT 15 lookup"
            yield "DEBIT 16 lookup"
            yield f"END {total}"

    def test_growth_targets_survive_layout_changes(self):
        baseline = summarize(self.root, "baseline", self.events("baseline"))
        candidate = summarize(self.root, "candidate", self.events("candidate"))
        self.assertIn("small\tnode storage\t1\t1\t120\t56\t-64", compare(baseline, candidate))

    def test_balanced_changes_still_break_order(self):
        baseline = summarize(self.root, "baseline", self.events("baseline"))
        for first, middle, last in [
            ("DEBIT 16 lookup", "SLOT 15 lookup", "DEBIT 14 lookup"),
            ("DEBIT 15 lookup", "SLOT 15 lookup", "DEBIT 15 lookup"),
            ("SLOT 15 lookup", "DEBIT 14 lookup", "DEBIT 16 lookup"),
        ]:
            with self.subTest(first=first):
                edits = {"DEBIT 14 lookup": first, "SLOT 15 lookup": middle, "DEBIT 16 lookup": last}
                rows = (edits.get(row, row) for row in self.events("candidate"))
                with self.assertRaisesRegex(ValueError, "sequence changed"):
                    compare(baseline, summarize(self.root, "candidate", rows))
        rows = (row.replace("2 1 56 example", "2 2 28 example")
                for row in self.events("candidate"))
        with self.assertRaisesRegex(ValueError, "sequence changed"):
            compare(baseline, summarize(self.root, "candidate", rows))

    def test_order_does_not_replace_invoice_reconciliation(self):
        baseline = summarize(self.root, "baseline", self.events("baseline"))
        rows = (row.replace("2 1 56 example", "2 1 55 example")
                for row in self.events("candidate"))
        with self.assertRaisesRegex(ValueError, "unexplained ledger delta"):
            compare(baseline, summarize(self.root, "candidate", rows))

    def test_invalid_events_cannot_offset_another_charge(self):
        for event in [
            "DEBIT -1 lookup", "SLOT 0 lookup", "DEBIT 1 ", "SLOT 1 a\tb",
            "ARRAY elsewhere/arena.rs 1 1 136 example::arena::Arena",
            f"ARRAY {self.arena} 0 1 1 u8",
            f"ARRAY {self.arena} 1 1 136 example::arena::Node",
            f"ARRAY {self.arena} 2 1 32 example::arena::Node",
            f"ARRAY {self.arena} 3 1 2 u8",
            f"ARRAY {self.arena} 3 1 1 u8",
        ]:
            with self.subTest(event=event):
                rows = list(self.events("baseline"))
                rows.insert(rows.index("DEBIT 16 lookup"), event)
                with self.assertRaises(ValueError):
                    summarize(self.root, "baseline", rows)


if __name__ == "__main__":
    unittest.main()
