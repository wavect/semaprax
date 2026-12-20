import unittest
from unittest.mock import patch
from pathlib import Path

from common import CheckedFailure
from packed_metrics import binding, summarize, compare


class Metrics(unittest.TestCase):
    def test_summary_wins_ties_losses(self):
        rows = [
            {
                "direct": {"bytes": a, "seed_1_steps": a, "seed_17_steps": a},
                "packed": {"bytes": b, "seed_1_steps": b, "seed_17_steps": b},
            }
            for a, b in [(10, 9), (10, 10), (10, 11)]
        ]
        result = summarize(rows, "direct")
        self.assertEqual(
            result["bytes"],
            {"baseline": 30, "packed": 30, "wins": 1, "ties": 1, "losses": 1},
        )

    def test_digest_binds_each_field_and_order(self):
        records = [("a", b"1", 1), ("b", b"2", 2)]
        direct, folded, packed = [b"a", b"b"], [b"c", b"d"], [b"e", b"f"]
        digest = binding(records, direct, folded, packed)
        self.assertNotEqual(digest, binding(records, direct, folded, [b"e", b"g"]))
        self.assertNotEqual(
            digest,
            binding(
                list(reversed(records)),
                list(reversed(direct)),
                list(reversed(folded)),
                list(reversed(packed)),
            ),
        )
        self.assertNotEqual(
            digest, binding([("a", b"1 ", 1), records[1]], direct, folded, packed)
        )

    def test_invalid_inventory_refuses_before_execution(self):
        with patch("packed_metrics.run_fixed") as run:
            with self.assertRaises(CheckedFailure):
                compare(
                    Path("/a"), Path("/b"), [("a", b"1", 1)], [], [], [], Path("/tmp")
                )
            run.assert_not_called()


class Receipts(unittest.TestCase):
    def test_refuse_mutated_observations(self):
        from copy import deepcopy
        from packed_evidence import load, verify

        original = load()
        verify(*original)
        for key in ("source", "name", "value"):
            result, direct, folded = deepcopy(original)
            result["metrics"]["cases"][0][key] = "changed"
            with self.subTest(key=key), self.assertRaises(CheckedFailure):
                verify(result, direct, folded)
        result, direct, folded = deepcopy(original)
        direct["samples"][0][1] = -1
        with self.assertRaises(CheckedFailure):
            verify(result, direct, folded)
        result, direct, folded = deepcopy(original)
        result["sources"]["Packed.lean"] = "changed"
        with self.assertRaises(CheckedFailure):
            verify(result, direct, folded)

    def test_transport_refuses_missing_or_duplicated_chunk(self):
        from packed_evidence import unpack

        record = b"PACKED_RESULT 0 {}\nPACKED_DIRECT 0 {}\nPACKED_FOLDED 0 {}\n"
        self.assertEqual(unpack(record), ({}, {}, {}))
        for bad in (
            record + record,
            record.replace(b"DIRECT 0", b"DIRECT 2"),
            record.split(b"PACKED_FOLDED")[0],
            record + b"extra\n",
        ):
            with self.subTest(data=bad), self.assertRaises(CheckedFailure):
                unpack(bad)


if __name__ == "__main__":
    unittest.main()
