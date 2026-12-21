"""Replay archived counts and outcomes without starting a compiler or generated code."""

import hashlib
import itertools
import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import interactions as i  # noqa: E402

PIN = "sha256:4cdc834835c14912e1dd6e8984016763c7ba576a4e70126cd147b1c6a281c954"


class Interactions(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        raw = (i.HERE / "interactions.json").read_bytes()
        i.c.require(i.c.digest(raw) == PIN, "interaction archive changed")
        cls.data = json.loads(raw)
        cls.enc = i.c.encoders()
        cls.pairs = {k: json.loads(v["text"]) for k, v in cls.data["pairs"].items()}

    def test_driver_fixtures_and_predecessors(self):
        self.assertEqual(self.data["schema"], "semaprax.intent-interactions.v1")
        tools = self.data["tools"]
        self.assertEqual(tools["upstream"], i.r.s.UPSTREAM)
        self.assertEqual(tools["history"], {**i.r.HISTORY, "reruns.json": i.ARCHIVE})
        for category, base in (("drivers", i.c.ROOT), ("history", i.HERE)):
            for name, digest in tools[category].items():
                self.assertEqual(
                    hashlib.sha256((base / name).read_bytes()).hexdigest(), digest, name
                )
        previous = json.loads((i.HERE / "reruns.json").read_bytes())
        for name, row in self.data["intent"].items():
            self.assertEqual(row, previous["intent"][name])

    def test_all_costs_and_evidence_links(self):
        def check(row):
            self.assertEqual(row["cost"], i.c.measure(row["text"].encode(), self.enc))

        for group in ("intent", "summaries", "pairs", "portable"):
            for name, row in self.data[group].items():
                check(row)
                if name.endswith("_brief"):
                    full = self.data[group][name.removesuffix("_brief")]
                    self.assertEqual(
                        json.loads(row["text"])["evidence"], full["cost"]["sha256"]
                    )
                    self.assertEqual(row["exit"], full["exit"])
        for name, _, src in i.programs("intent"):
            item = self.data["generated"][name]
            self.assertEqual(i.c.digest(src), item["source"])
            self.assertEqual(
                i.c.measure(item["generated"].encode(), self.enc), item["cost"]
            )
            check(item["emit"])
            check(item["test"])

    def test_what_generated_tests_actually_exercise(self):
        rows = self.data["generated"]
        for name in ("mixed", "mixed_fixed"):
            self.assertIn("edge(1, true)", rows[name]["generated"])
            self.assertIn("assert(__r == x)", rows[name]["generated"])
            self.assertIn("undeclared variable 'x'", rows[name]["test"]["text"])
            self.assertEqual(rows[name]["test"]["exit"], 1)
        for name in ("constant", "constant_fixed"):
            self.assertIn("edge(1, true)", rows[name]["generated"])
            self.assertIn("1 passed", rows[name]["test"]["text"])
        for name in ("wide", "center", "wide_fixed"):
            raw = rows[name]["generated"]
            self.assertEqual(raw, rows["wide"]["generated"])
            for var in "xy":
                self.assertIn(f"let mutable {var}: Int = 35;", raw)
                self.assertIn(f"while {var} <= 65", raw)
            self.assertEqual(rows[name]["test"]["exit"], int(name == "center"))
        self.assertIn("Postcondition failed", rows["center"]["test"]["text"])

    def test_singles_and_pairs_recounted_from_concrete_arguments(self):
        for key, row in self.pairs.items():
            if key.endswith("_brief"):
                continue
            planned, covered = set(), set()
            for item in row["rows"]:
                args = item["arguments"]
                evidence = item["evidence"]
                self.assertEqual(args, [a["value"] for a in evidence["arguments"]])
                self.assertEqual(evidence["revision"], row["guided"]["revision"])
                values = [int({"true": "1", "false": "0"}.get(v, v)) for v in args]
                interactions = {
                    (0, values[0]),
                    (1, values[1]),
                    (0, values[0], 1, values[1]),
                }
                planned.update(interactions)
                if evidence["outcome"]["kind"] == "returned":
                    covered.update(interactions)
            self.assertEqual(len(planned), row["planned"])
            self.assertEqual(len(covered), row["covered"])
            missing = set(map(tuple, row["uncovered"]))
            self.assertFalse(missing & covered)
            self.assertEqual(len(covered | missing), row["obligations"])
            self.assertEqual(
                row["counts"]["returned"], sum(x["exit"] == 0 for x in row["rows"])
            )

    def test_repairs_rejections_and_reduced_budgets(self):
        for name, _, src in i.programs("spx"):
            row = self.pairs[name]
            self.assertEqual(row["source"], i.c.digest(src))
            fixed = name.endswith("_fixed")
            self.assertEqual(row["decision"], "covered" if fixed else "counterexample")
            self.assertEqual(row["counts"]["ensures"], int(not fixed))
            self.assertEqual(self.data["pairs"][name]["exit"], int(not fixed))
            if not fixed:
                defect = next(x for x in row["rows"] if x["kind"] == "ensures")
                self.assertEqual(defect["evidence"]["site"]["phase"], "ensures")
                expected = (
                    ["50", "50"]
                    if name == "center"
                    else ["100", "100" if name == "wide" else "true"]
                )
                self.assertEqual(defect["arguments"], expected)
        self.assertEqual(self.pairs["guard"]["counts"]["requires"], 6)
        self.assertEqual(self.pairs["guard"]["covered"], 18)
        self.assertEqual(self.pairs["small"]["counts"]["returned"], 4)
        self.assertEqual(self.pairs["small"]["covered"], 12)
        sample = [r["arguments"] for r in self.pairs["small"]["rows"]]
        self.assertEqual(sample[:2], [["100", "100"], ["0", "0"]])
        self.assertEqual(len({x for x, y in sample}), 4)
        self.assertEqual(len({y for x, y in sample}), 4)
        self.assertEqual(
            self.pairs["center"]["guided"]["observation"]["outcome"],
            "no_counterexample_observed",
        )
        self.assertEqual(self.pairs["wide"]["guided"]["attempted"], 2)
        self.assertEqual(self.pairs["small"]["decision"], "incomplete")
        for key, axis in (("wide", [0, 1, 99, 100]), ("center", [0, 1, 50, 99, 100])):
            self.assertEqual(
                {
                    tuple(map(int, item["arguments"]))
                    for item in self.pairs[key]["rows"]
                },
                set(itertools.product(axis, repeat=2)),
            )

    def test_per_name_and_per_target_counts(self):
        p = self.data["portable"]
        for name, n in (("broken", 1), ("fixed", 0)):
            row = json.loads(p[name]["text"])
            self.assertEqual(row["selected"], sorted(i.r.IDS))
            self.assertEqual(
                row["counts"], dict(total=7, passed=7 - n, failed=n, incomplete=0)
            )
            self.assertEqual(
                set(row["target_counts"]), {"native", "interpreter", "wasm"}
            )
            for counts in row["target_counts"].values():
                self.assertEqual(counts, dict(passed=7 - n, failed=n, incomplete=0))
            for case in row["cases"]:
                for observation in case["lanes"].values():
                    self.assertEqual(observation["status"], "observed")
                    self.assertEqual(
                        observation["outcome"],
                        {"failure": "ensures"}
                        if n and case["id"] == "probe.nested"
                        else {"returned": "0"},
                    )
        self.assertEqual(json.loads(p["one"]["text"])["selected"], ["probe.good"])
        self.assertEqual(p["broken_summary"]["exit"], 1)
        self.assertEqual(
            p["broken_summary"]["text"],
            "pass/fail/incomplete cases 6/1/0 interpreter 6/1/0 native 6/1/0 wasm 6/1/0\n",
        )
        self.assertEqual(self.data["intent"]["all"]["text"].count("wasm: skipped"), 7)

    def test_summary_costs_and_exit(self):
        s = self.data["summaries"]
        self.assertEqual(s["broken"]["text"], "suite 7 passed 1 failed 0 skipped\n")
        self.assertEqual(s["main"]["text"], s["broken"]["text"])
        self.assertNotEqual(s["main"]["source"], s["broken"]["source"])
        self.assertEqual(s["fixed"]["text"], "suite 8 passed 0 failed 0 skipped\n")
        for key in ("broken", "fixed", "one", "failure", "main"):
            self.assertEqual(s[key]["exit"], int(key in ("broken", "failure", "main")))
            for enc in ("cl100k_base", "o200k_base"):
                self.assertLess(
                    s[key]["cost"][enc], self.data["intent"]["js_quiet"]["cost"][enc]
                )
