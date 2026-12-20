"""Mutation checks against actual captured responses and rotated timings."""

import copy
import importlib.util
import json
from pathlib import Path
import unittest

here = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("outline_measure", here / "measure.py")
driver = importlib.util.module_from_spec(spec)
spec.loader.exec_module(driver)


class Evidence(unittest.TestCase):
    def test_receipt_mutations(self):
        for file in ("local", "replay"):
            receipt = json.loads((here / (file + ".json")).read_bytes())
            for language, data in receipt["languages"].items():
                driver.check_result(language, data)
                for change in (
                    lambda d: d["observations"][0]["symbols"].pop(),
                    lambda d: d["observations"][0]["symbols"][0]["selectionRange"][
                        "start"
                    ].update(character=0),
                    lambda d: d["source_sha256"].reverse(),
                    lambda d: d["observations"][1]["symbols"].__setitem__(
                        0, d["observations"][0]["symbols"][0] | {"name": "stale"}
                    ),
                    lambda d: d["query_traffic"].pop(),
                    lambda d: d["wire_sha256"]["sent_wire"].pop(),
                    lambda d: d["raw"][2]["timings"][0].clear(),
                    lambda d: d["median_ns"][1].__setitem__(1, 1),
                ):
                    mutated = copy.deepcopy(data)
                    change(mutated)
                    with self.assertRaises(ValueError):
                        driver.check_result(language, mutated)
                if language == "semaprax":
                    for change in (
                        lambda r: r["children"].pop(),
                        lambda r: r.update(detail="probe.choice"),
                        lambda r: r["children"][0].update(detail=""),
                    ):
                        rows = copy.deepcopy(data["observations"][0]["symbols"])
                        change(rows[0])
                        with self.assertRaises(ValueError):
                            driver.inspect_symbols(language, 0, rows)

    def test_replay_preserves_all_nontiming_evidence(self):
        def stable(name):
            result = json.loads((here / name).read_bytes())
            for row in result["languages"].values():
                row.pop("raw")
                row.pop("median_ns")
            return result

        self.assertEqual(stable("local.json"), stable("replay.json"))
