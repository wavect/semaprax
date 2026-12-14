"""Offline corruption controls for the scoped #904 packet."""
import csv
import json
import unittest
from unittest.mock import patch

import replay


class SelectorReceipts(unittest.TestCase):
    def setUp(self):
        with (replay.HERE / "historic-selectors.tsv").open() as stream:
            self.inventory = list(csv.DictReader(stream, delimiter="\t"))
        self.receipts = {f"{name}/receipt.json": replay.load(f"{name}/receipt.json")
                         for name in ("runtime-results", "semantic", "frame", "custody")}
        self.enterContext(patch.object(replay, "load", side_effect=self.receipts.__getitem__))

    def test_receipt_order_is_irrelevant(self):
        self.inventory.reverse()
        self.receipts["runtime-results/receipt.json"]["results"].reverse()
        self.receipts["semantic/receipt.json"]["cases"].reverse()
        replay.verify_results(self.inventory)

    def test_every_selector_requires_one_success(self):
        for name, packet in self.receipts.items():
            rows = packet.get("results", packet.get("cases", [packet]))
            for row in rows:
                for field, value in (("status", 1), ("status", False),
                                     ("selector", "wrong::" + row["selector"].split("::")[-1])):
                    with self.subTest(name=name, selector=row["selector"], field=field):
                        with patch.dict(row, {field: value}), self.assertRaises(ValueError):
                            replay.verify_results(self.inventory)

    def test_duplicates_and_omissions_do_not_cancel(self):
        for suite, key in (("runtime-results", "results"), ("semantic", "cases")):
            receipt = self.receipts[f"{suite}/receipt.json"]
            rows = receipt[key]
            for bad in (rows[:-1], rows + rows[:1], rows[:-1] + rows[:1]):
                with patch.dict(receipt, {key: bad}), self.assertRaises(ValueError):
                    replay.verify_results(self.inventory)

    def test_scope_and_inventory_must_match(self):
        packet = self.receipts["runtime-results/receipt.json"]
        for field in ("applications_passed_original_cap", "historical_matched_frame_images_executed",
                      "independently_financed_run_public_executed", "historic_selector_inventory_sha256",
                      "source_bindings_sha256"):
            with patch.dict(packet, {field: not packet[field]}), self.assertRaises(ValueError):
                replay.verify_results(self.inventory)


class PairedReceipt(unittest.TestCase):
    def setUp(self):
        self.lines = (replay.HERE / "runtime-results/calls64-paired-excerpt.txt").read_text().splitlines()

    def test_complete_pair_and_unrelated_runs(self):
        expected = replay.load("runtime-results/calls64-paired-receipt.json")
        other = self.lines[-1].replace(replay.CALLS64, "0" * 64)
        self.assertEqual(replay.calls64_receipt([self.lines[0], other, *self.lines]), expected)
        for lines in (self.lines[1:], self.lines * 2, [self.lines[0], other, *self.lines[1:]]):
            with self.assertRaises(ValueError):
                replay.calls64_receipt(lines)

    def test_partial_matches_and_conflicting_reference_counters(self):
        for old, new in (("started: 8", "started: 80"), ("completed: 8", "completed: 80"),
                         ("max_receivers=8", "max_receivers=80"), ("started: 8", "started: 8, started: 7"),
                         ("first_refusal: None", "first_refusal: Some(0)"),
                         ("charged: 9762916", "charged: 268435457"),
                         ("work: 2890614", "work: 512000001")):
            with self.subTest(field=old):
                self.assertIn(old, self.lines[0])
                with self.assertRaises(ValueError):
                    replay.calls64_receipt([self.lines[0].replace(old, new), *self.lines[1:]])

    def test_primary_budget_and_complete_release(self):
        primary = replay.load("runtime-results/calls64-paired-receipt.json")["primary"]
        for key, value in (("live", False), ("live", 1), ("paid", -1), ("paid", (64 << 20) + 1),
                           ("frame_align", 0), ("acquired_capacity", 0), ("invalid", True),
                           ("overflow", True), ("complete", False), ("freed", 0)):
            with self.subTest(field=key), self.assertRaises(ValueError):
                row = "OPT904_JSON " + json.dumps({**primary, key: value})
                replay.calls64_receipt([*self.lines[:-1], row])


if __name__ == "__main__":
    unittest.main()
