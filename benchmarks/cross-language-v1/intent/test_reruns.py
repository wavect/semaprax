"""Check the frozen comparisons without invoking either compiler."""

import hashlib
import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import reruns as r  # noqa: E402

PIN = "sha256:82b15f0dff83492e4c3f1ebf0800be7722cba24143c060645fcddee3efb17ebd"


class Reruns(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        raw = (r.HERE / "reruns.json").read_bytes()
        r.c.require(r.c.digest(raw) == PIN, "reruns archive drift")
        cls.archive = json.loads(raw)
        cls.i = cls.archive["intent"]
        cls.p = cls.archive["project"]
        cls.suite = cls.archive["coverage"]

    def test_driver_history_and_every_response(self):
        self.assertEqual(self.archive["schema"], "semaprax.intent-reruns.v1")
        tools = self.archive["tools"]
        self.assertEqual(tools["history"], r.HISTORY)
        for key, base in (("drivers", r.c.ROOT), ("history", r.HERE)):
            for name, digest in tools[key].items():
                self.assertEqual(
                    hashlib.sha256((base / name).read_bytes()).hexdigest(), digest, name
                )
        enc = r.c.encoders()
        for group in (self.i, self.p, self.suite):
            for name, row in group.items():
                self.assertEqual(
                    row["cost"], r.c.measure(row["text"].encode(), enc), name
                )
                self.assertIn(row["stream"], ("stdout", "stderr"))

    def test_filter_and_target_controls(self):
        i = self.i
        self.assertEqual(i["list"]["text"].splitlines(), list(r.IDS))
        self.assertEqual(i["list_none"]["text"], "")
        self.assertEqual(i["missing"]["exit"], 1)
        self.assertIn("1 passed", i["js_one"]["text"])
        self.assertIn("2 passed", i["js_prefix"]["text"])
        self.assertEqual(i["js_control"]["stream"], "stderr")
        excluded = i["js_control"]["text"].split("output: EXCLUDED_CASE_WAS_RUN\n")[1]
        self.assertEqual([x["name"] for x in json.loads(excluded)], list(r.IDS))
        self.assertEqual(i["js_omitted"]["text"], "No tests ran.\n")
        self.assertEqual(i["js_omitted"]["exit"], 0)
        self.assertIn("7 skipped", i["wasm"]["text"])
        self.assertEqual(i["wasm"]["exit"], 0)
        self.assertEqual(i["all"]["text"].count("wasm: skipped"), 7)
        self.assertIn("6 passed, 1 failed, 0 diverged, 0 skipped", i["all"]["text"])
        self.assertIn("7 passed", i["repaired"]["text"])

    def test_reruns_match_whole_cases_and_recover_exact_bytes(self):
        p = self.p
        whole = {
            row["stable_id"]: row for row in json.loads(p["whole"]["text"])["cases"]
        }
        self.assertEqual(p["list_lines"]["text"].splitlines(), sorted(r.IDS))
        self.assertEqual(sorted(whole), sorted(r.IDS))
        for name in ("list", "four", "good", "nested"):
            full, brief, lines = (p[name + s] for s in ("", "_brief", "_lines"))
            self.assertEqual(
                [x["exit"] for x in (full, brief, lines)], [int(name == "nested")] * 3
            )
            row, short = json.loads(full["text"]), json.loads(brief["text"])
            self.assertEqual(short["evidence"], full["cost"]["sha256"])
            self.assertEqual(row["project_revision"], short["project_revision"])
            self.assertIs(row["suite_executed"], False)
            if name != "list":
                self.assertEqual(row["cases"], [whole["probe." + name]])
                expected = (
                    "FAIL probe.nested ensures\n"
                    if name == "nested"
                    else f"PASS probe.{name}\n"
                )
                self.assertEqual(lines["text"], expected)
        self.assertEqual(p["two"], p["reversed"])
        self.assertEqual(json.loads(p["main_failed"]["text"])["outcome"]["value"], "19")
        self.assertIs(json.loads(p["isolated"]["text"])["passed"], True)
        for key in ("missing", "stale"):
            self.assertEqual(json.loads(p[key]["text"])["code"], "SPX-F117")
            self.assertEqual(p[key]["exit"], 1)

    def test_coordinates_replay_and_repair(self):
        p = self.p
        fault = json.loads(p["site"]["text"])
        site = fault["site"]
        self.assertEqual(
            (fault["function"], fault["arguments"][0]["value"]), ("probe.apply", "40")
        )
        self.assertEqual(
            (
                site["function"],
                site["arguments"][0]["value"],
                site["phase"],
                site["index"],
            ),
            ("probe.step", "41", "ensures", 1),
        )
        source = (r.HERE / "suite.spx").read_bytes()
        self.assertEqual(source[site["start"] : site["end"]], b"result == x + 1")
        self.assertEqual(
            site["range"],
            {
                "start": {"line": 7, "character": 12},
                "end": {"line": 7, "character": 27},
            },
        )
        self.assertEqual(p["site"], p["verified"])
        self.assertEqual(p["stale_site"]["exit"], 1)
        self.assertIn("receipt mismatch", p["stale_site"]["text"])
        self.assertEqual(
            json.loads(p["repaired_site"]["text"])["outcome"]["value"], "42"
        )
        self.assertEqual(p["repaired"]["exit"], 0)

    def test_failed_support_and_threshold(self):
        rows = {k: json.loads(v["text"]) for k, v in self.suite.items()}
        self.assertEqual(
            rows["brief"]["evidence"], self.suite["full"]["cost"]["sha256"]
        )
        self.assertEqual(rows["full"]["counts"]["covered"], 7)
        self.assertEqual(
            rows["full"]["minimum_roots"], ["check.b", "check.c", "check.f"]
        )
        self.assertEqual(rows["twice"]["minimum_roots"], list(r.ROOTS[:6]))
        self.assertEqual(rows["full"]["clauses"][-1]["supported_by"], ["check.f"])
        self.assertEqual(rows["failed"]["counts"]["covered"], 6)
        last = rows["failed"]["clauses"][-1]
        self.assertTrue(last["reached"])
        self.assertEqual(last["supported_by"], [])
        for name in ("twice", "failed"):
            self.assertEqual(rows[name]["counts"]["below_minimum"], 1)
            self.assertEqual(self.suite[name]["exit"], 3)

    def test_interaction_costs_include_discovery_and_recovery(self):
        for enc, recovery, whole in (
            ("o200k_base", 409, 626),
            ("cl100k_base", 400, 611),
        ):

            def total(group, *keys):
                return sum(group[k]["cost"][enc] for k in keys)

            self.assertEqual(total(self.i, "list", "js_one"), 55)
            self.assertEqual(total(self.i, "list", "js_one_quiet"), 43)
            self.assertEqual(total(self.p, "list_lines", "four_lines"), 32)
            self.assertEqual(total(self.p, "list_lines", "nested_lines"), 33)
            self.assertEqual(total(self.p, "nested_brief", "nested"), recovery)
            self.assertEqual(total(self.p, "whole"), whole)
            self.assertEqual(
                total(self.p, "list_lines", "four_lines", "four_lines", "four_lines"),
                42,
            )
        self.assertIn("probe.nested", self.i["js_nested"]["text"])
        self.assertIn("Postcondition failed", self.i["js_nested"]["text"])
        self.assertEqual(self.i["js_nested_quiet"]["exit"], 1)
        self.assertEqual(self.i["js_nested_quiet"]["cost"]["o200k_base"], 16)
