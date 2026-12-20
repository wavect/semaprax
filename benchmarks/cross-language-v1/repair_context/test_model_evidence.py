import copy
import unittest

from common import CheckedFailure, strict_json
from model_evidence import BASE, guest, verify


class ModelReceipts(unittest.TestCase):
    def setUp(self):
        self.pair, self.write = [
            strict_json((BASE / f"{name}-observations.json").read_bytes(), name)
            for name in ("model", "write")
        ]

    def test_exact_published_receipts(self):
        verify(self.pair, self.write)

    def test_coverage_and_identity(self):
        for mutation in (
            "missing",
            "extra",
            "swap",
            "stale",
            "exit",
            "stdout",
            "source",
            "seed",
            "count",
        ):
            with self.subTest(mutation=mutation), self.assertRaises(CheckedFailure):
                changed = copy.deepcopy(self.write)
                cases = changed["cases"]
                if mutation == "missing":
                    cases.pop()
                elif mutation == "extra":
                    cases.append(cases[0])
                elif mutation == "swap":
                    cases.reverse()
                elif mutation == "stale":
                    cases[0]["guest"] = self.pair["cases"][0]["semaprax"]
                elif mutation == "exit":
                    cases[0]["full_status"] = 0
                elif mutation == "stdout":
                    cases[0]["output"] = "00"
                elif mutation == "source":
                    cases[0]["source"] = "stale"
                elif mutation == "seed":
                    cases[0]["guest"]["runs"].pop()
                else:
                    cases[0]["guest"]["runs"][1]["steps"] += 1
                verify(self.pair, changed)

    def test_model_requirements_independent_of_baseline(self):
        row = self.pair["cases"][0]["semaprax"]
        for field, value in (("seed", 2), ("status", 1), ("steps", 0), ("steps", True)):
            corrupt = copy.deepcopy(row)
            corrupt["runs"][0][field] = value
            with self.assertRaises(CheckedFailure):
                guest(
                    corrupt, row["runner"], row["image"], (-21).to_bytes(8, "little", signed=True)
                )
