"""Offline controls for the registered frame diagnostic and its cost table."""
from copy import deepcopy
from pathlib import Path
import runpy
import unittest

PACKAGE = Path(__file__).resolve().parents[1] / "opt904-matched-observation"
COSTS = runpy.run_path(str(PACKAGE / "frame_costs.py"))


class FrameCosts(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.groups, cls.receipt = COSTS["observations"]()

    def test_all_ten_rows_match_the_published_table_and_keep_refusals(self):
        report = COSTS["reconcile"](self.groups, self.receipt)
        self.assertIs(report["qualified"], False)
        self.assertIs(report["application_admission_proven"], False)
        self.assertIs(report["opt904_only_total_invoice_savings_proven"], False)
        receipts = [row["first_refusal"] for row in report["calls64_refusals"]]
        self.assertEqual([(r["requested"], r["remaining"]) for r in receipts], [(48, 22), (2536, 171)])
        rows = report["observations"]
        self.assertEqual(len(rows), 10)
        self.assertEqual([r["fixture"] for r in rows if not r["same_sequence"]], ["witness", "borrowed"])
        self.assertEqual([r["fixture"] for r in rows if r["graph_status"] == "rejected"], ["borrowed"])
        table = []
        for row in rows:
            self.assertNotIn("accepted_graph", row)
            self.assertEqual(row["earlier_backing"], 224 * sum(row["earlier"]))
            self.assertEqual(row["later_backing"], 144 * sum(row["later"]))
            self.assertEqual(row["backing_delta"] + row["replacement_bill"], row["component_delta"])
            label = row["fixture"] + (" (graph rejected)" if row["graph_status"] == "rejected" else "")
            same = "same" if row["earlier"] == row["later"] else "changed"
            table.append(f"| {label} | {same} | {row['earlier_backing']:,} | {row['later_backing']:,} | "
                         f"{row['replacement_bill']:,} | {row['component_delta']:+,} | {row['caller_delta']:+,} |")
        self.assertIn("\n".join(table), (PACKAGE / "FRAME-COSTS.md").read_text(encoding="utf-8"))

    def test_retained_fixture_payment_or_field_drift_is_fatal(self):
        for key, value in (("paid", True), ("replacement_bill", 1), ("extra", None),
                           ("source_sha256", "0" * 64), ("accepted_graph_sha256", "0" * 64),
                           ("requested_capacities", [])):
            with self.subTest(key=key), self.assertRaisesRegex(RuntimeError, "retained fields"):
                changed = deepcopy(self.receipt)
                changed["current"]["records"][0][key] = value
                COSTS["reconcile"](self.groups, changed)
        for arm in ("old", "current"):
            changed = deepcopy(self.receipt)
            changed[arm]["calls64_refusal"]["first_refusal"]["requested"] += 1
            with self.assertRaisesRegex(RuntimeError, "retained fields"):
                COSTS["reconcile"](self.groups, changed)

    def test_registered_source_graph_and_capacity_drift_is_fatal(self):
        with self.assertRaisesRegex(RuntimeError, "registered log drift"):
            COSTS["Archive"](b"")
        for field, value, reason in (
                ("source", "different", "source mismatch"),
                ("accepted_graph", "{}", "graph identity"),
                ("accepted_graph_sha256", "0" * 64, "graph identity"),
                ("requested_capacities", [], "registered replay"),
                ("full_frame_backing", 0, "frame invoice")):
            with self.subTest(field=field), self.assertRaisesRegex(RuntimeError, reason):
                changed = deepcopy(self.groups)
                changed[COSTS["runner"]["REJECTED_SOURCE"]]["full"][field] = value
                COSTS["reconcile"](changed, self.receipt)
        with self.assertRaisesRegex(RuntimeError, "source mismatch"):
            COSTS["reconcile"](dict(reversed(self.groups.items())), self.receipt)
        for bad in ([], [False], [True], [-1], [0]):
            with self.assertRaisesRegex(RuntimeError, "positive frame sequence"):
                COSTS["backing"]({"requested_capacities": bad}, 224)
