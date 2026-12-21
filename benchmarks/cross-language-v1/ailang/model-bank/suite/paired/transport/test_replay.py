"""Offline accounting and refusal checks without executing model code."""

import json
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import replay as r  # noqa: E402


class Trial(unittest.TestCase):
    def test_inventory_and_prompt_drift(self):
        files, banks = r.load()
        self.assertEqual(len(files), 13)
        self.assertEqual(tuple(banks), r.ORDER)
        self.assertEqual(sum(map(len, banks.values())), 12)
        read = r.c.read

        def drift(path):
            original = read(path)
            return original + b"\n" if path.name == "expr-spx.txt" else original

        with (
            patch.object(r.c, "read", side_effect=drift),
            self.assertRaisesRegex(ValueError, "prompt mismatch"),
        ):
            r.load()

    def test_model_pairing(self):
        read = r.c.read

        def dropped(path):
            raw = read(path)
            if path.name == "expr-ailang-2.json":
                data = json.loads(raw)
                data["rows"].reverse()
                return json.dumps(data).encode()
            return raw

        with (
            patch.object(r.c, "read", side_effect=dropped),
            self.assertRaisesRegex(ValueError, "model pairing"),
        ):
            r.load()

    def test_replay_checks_each_task_and_execution_mode(self):
        receipt = r.HERE / "results.json"
        report = json.loads(r.c.read(receipt))
        self.assertEqual(report["files"], r.load()[0])
        self.assertEqual(len(report["controls"]), 16)
        for key, batch in report["batches"].items():
            for row in batch["rows"]:
                self.assertEqual(set(row["tasks"]), set(r.p.TASKS))
                for lane, accepted in row["accepted"].items():
                    verdicts = []
                    for item in row["tasks"].values():
                        phases = item[lane]["phases"]
                        expected = {"project"} if "spx" in key else set(r.c.MODES)
                        self.assertEqual(set(phases), expected)
                        self.assertEqual(item[lane]["passed"], r.c.outcome(phases))
                        verdicts.append(item[lane]["passed"])
                    self.assertEqual(accepted, all(verdicts))
        report["batches"]["file-spx"]["passed"]["raw"] += 1
        with self.assertRaisesRegex(ValueError, "stale score"):
            r.c.suite.render(report, receipt)


if __name__ == "__main__":
    unittest.main()
