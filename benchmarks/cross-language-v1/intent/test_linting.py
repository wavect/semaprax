"""Check archived lint outputs, evidence and token counts offline."""

import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import linting as l  # noqa: E402

PIN = "sha256:1aa0a93e35df8a20f6845acafafe5e88466392ec2ae9530a27f9be12530af8a8"


class Linting(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        raw = (l.HERE / "linting.json").read_bytes()
        l.c.require(l.c.digest(raw) == PIN, "lint archive changed")
        doc = json.loads(raw)
        l.c.require(doc["schema"] == "semaprax.intent-linting.v1", "wrong schema")
        cls.rows = doc["rows"]
        cls.tools = doc["tools"]
        l.validate(cls.rows)

    def test_pins(self):
        self.assertEqual(self.tools["drivers"], l.drivers())
        self.assertEqual(self.tools["history"], l.HISTORY)
        self.assertEqual(self.tools["upstream"], l.r.s.UPSTREAM)
        for name, value in l.HISTORY.items():
            self.assertEqual(l.digest(l.HERE / name), value)

    def test_costs_and_streams(self):
        enc = l.c.encoders()
        for key, row in self.rows.items():
            with self.subTest(key=key):
                self.assertEqual(
                    row["exit"],
                    int(
                        key
                        in {
                            "stale",
                            "invalid_review",
                            "invalid_check",
                            "regression",
                            "regression_brief",
                            "incomplete",
                            "incomplete_brief",
                        }
                    ),
                )
                self.assertEqual(bool(row["stderr"]), key in {"invalid_check", "stale"})
                self.assertNotEqual(bool(row["stdout"]), bool(row["stderr"]))
                self.assertEqual(
                    row["cost"],
                    l.c.measure((row["stdout"] + row["stderr"]).encode(), enc),
                )
        for model in ("o200k_base", "cl100k_base"):
            self.assertLess(
                self.rows["lines"]["cost"][model],
                self.rows["intent_lint"]["cost"][model],
            )
            for key in ("fixed", "incomplete", "regression", "shifted"):
                self.assertLess(
                    self.rows[key + "_brief"]["cost"][model],
                    self.rows[key]["cost"][model],
                )

    def test_coordinates_and_categories(self):
        source = (l.HERE / "lint.spx").read_bytes()
        report = json.loads(self.rows["review"]["stdout"])
        self.assertEqual(report["source"], l.c.digest(source))
        self.assertEqual(
            report["counts"], {f"SPX-LINT00{i}": 1 + (i == 6) for i in range(4, 10)}
        )
        self.assertEqual(len(report["functions"]), 5)
        warnings = self.rows["intent_lint"]["stdout"]
        for name in ("bare", "spec", "dead", "stuck"):
            self.assertIn("'" + name + "'", warnings)
        for name in ("lower", "flag", "used"):
            self.assertNotIn("'" + name + "'", warnings)
        self.assertIn("lint warnings 0", self.rows["default"]["stdout"])
        lines = self.rows["lines"]["stdout"].splitlines()
        self.assertEqual(lines.pop(0) + "\n", self.rows["summary"]["stdout"])
        labels = [
            "no contracts",
            "no ensures",
            "contract only spec",
            "unused parameter dead",
            "ensures true",
            "never reassigned stuck",
            "never reassigned flag",
        ]
        for f, line, label, name in zip(
            report["findings"],
            lines,
            labels,
            ["bare", "lower", "spec", "dead", "true", "stuck", "flag"],
            strict=True,
        ):
            start = f["start"]
            self.assertEqual(f["line"], 1 + source[:start].count(b"\n"))
            self.assertEqual(source[start : f["end"]], name.encode())
            self.assertEqual(line, f"{f['line']}@{start} {label}")
        self.assertEqual(report["findings"][-1]["start"], source.index(b"flag = 3"))

    def test_repair_and_count_neutral_regression(self):
        plan = json.loads(self.rows["plan"]["stdout"])
        self.assertEqual(plan["source"], l.c.digest(l.REPAIR))
        self.assertEqual(len(plan["edits"]), 3)
        edited = l.REPAIR
        for edit in reversed(plan["edits"]):
            self.assertEqual(edited[edit["start"] : edit["end"]], b"_")
            edited = (
                edited[: edit["start"]]
                + edit["replacement"].encode()
                + edited[edit["end"] :]
            )
        self.assertEqual(edited, self.rows["preview"]["stdout"].encode())
        self.assertEqual(plan["candidate"]["source"], l.c.digest(edited))
        fixed = json.loads(self.rows["fixed"]["stdout"])
        self.assertEqual(fixed["after"]["source"], plan["candidate"]["source"])
        self.assertEqual(fixed["after"]["revision"], plan["candidate"]["revision"])
        regression = json.loads(self.rows["regression"]["stdout"])
        self.assertEqual(regression["before"]["total"], regression["after"]["total"])
        self.assertEqual(
            [x["subject"] for x in regression["entries"]], ["_hint", "_other"]
        )
        self.assertFalse(regression["passed"])
