"""Fast checks of oracle coverage, archived reports and fail-closed replay."""

from copy import deepcopy
import json
from pathlib import Path
import re
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import review as r  # noqa: E402
from review import corpus as c  # noqa: E402


class NumericReview(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.wire = r.read(r.HERE / "local.json")
        cls.report = json.loads(cls.wire)
        cls.std = r.read(r.STD).decode()

    def test_receipt_against_generated_programs(self):
        modules = self.report["modules"]
        self.assertEqual(self.report["schema"], "semaprax.numeric-review.v1")
        self.assertEqual(set(modules), {"widths", "evaluation", "library"})
        self.assertEqual(
            self.report["identity"]["sources"], r.identities({})["sources"]
        )
        self.assertEqual(self.report["identity"]["library"], r.file_digest(r.STD))
        self.assertEqual(
            set(self.report["identity"]["tools"]), {"helper", "clang", "node"}
        )
        ids = []
        for name, rows, source in c.modules(self.std):
            ids.extend(row.stable for row in rows)
            mod = modules[name]
            self.assertEqual(mod["artifacts"]["input.spx"], r.digest(source))
            self.assertEqual(
                set(mod["artifacts"]),
                {
                    "input.spx",
                    "cases.spx",
                    "graph.json",
                    "generated.c",
                    "probe.c",
                    "O0.o",
                    "O2.o",
                    "O0",
                    "O2",
                    "web/app.wasm",
                    "web/semaprax.js",
                    "web/semaprax.bindings.js",
                },
            )
            for value in [*mod["artifacts"].values(), mod["revision"]]:
                self.assertRegex(value, r"^sha256:[0-9a-f]{64}$")
            self.assertEqual(
                mod["cases"],
                r.compare(rows, {k: [row.expected for row in rows] for k in r.LANES}),
            )
        self.assertEqual(len(ids), 85)
        self.assertEqual(len(set(ids)), 85)
        self.assertEqual(
            r.project(self.report, full=True, verify=self.wire), (0, self.wire)
        )

    def test_all_std_num_functions_exercised(self):
        funcs = set(re.findall(r"^fn (\w+)\(", self.std, re.MULTILINE))
        self.assertEqual(len(funcs), 15)
        self.assertEqual(
            funcs,
            {
                name
                for row in c.library()
                for name in re.findall(r"(\w+)\(", row.expression)
            },
        )

    def test_signed_remainder_and_checked_widths(self):
        self.assertEqual(c.trunc_rem(-7, 3, 64), "ok|-1")
        self.assertEqual(c.trunc_rem(7, -3, 32), "ok|1")
        for bits in (32, 64):
            self.assertEqual(
                c.trunc_rem(-(1 << (bits - 1)), -1, bits), "semaprax.arithmetic.v1|7"
            )
            self.assertEqual(c.trunc_rem(1, 0, bits), "semaprax.arithmetic.v1|6")
        rows = {row.key: row.expected for row in c.widths()}
        self.assertEqual(rows["plus_exact"], "semaprax.convert.v1|1")
        self.assertEqual(rows["plus_over"], "semaprax.arithmetic.v1|1")
        self.assertEqual(rows["mul_over"], "semaprax.arithmetic.v1|3")
        self.assertEqual(rows["div_top"], "ok|9223372036854775807")

    def test_lazy_and_first_failure_expectations(self):
        rows = {row.key: row.expected for row in c.evaluation()}
        for i, status in enumerate(
            ("semaprax.convert.v1|1", "semaprax.arithmetic.v1|6")
        ):
            for name in ("args", "binary", "or_false", "and_true"):
                self.assertEqual(rows[f"{name}_{i}"], status)
            self.assertEqual(rows[f"or_true_{i}"], "ok|1")
            self.assertEqual(rows[f"and_false_{i}"], "ok|0")

    def test_spurious_agreement_does_not_replace_oracle(self):
        changed = deepcopy(self.report)
        row = changed["modules"]["widths"]["cases"][0]
        row["observed"] = dict.fromkeys(r.LANES, "ok|1")
        status, data = r.project(changed)
        self.assertEqual(status, 1)
        self.assertEqual(json.loads(data)["first"], row)

    def test_witness_and_replay_bind_every_observation(self):
        changed = deepcopy(self.report)
        rows = changed["modules"]["evaluation"]["cases"]
        rows[0]["observed"]["wasm"] = "semaprax.arithmetic.v1|6"
        rows[-1]["observed"]["O2"] = "ok|11"
        status, data = r.project(changed, focus=rows[-1]["id"])
        self.assertEqual(status, 1)
        summary = json.loads(data)
        self.assertEqual(summary["mismatches"], 2)
        self.assertEqual(summary["first"], rows[0])
        self.assertEqual(summary["witness"], rows[-1])
        self.assertEqual(summary["receipt"], r.digest(r.encode(changed)))
        with self.assertRaisesRegex(ValueError, "receipt mismatch"):
            r.project(changed, verify=self.wire)
        with self.assertRaisesRegex(ValueError, "receipt mismatch"):
            r.project(self.report, verify=self.wire + b" ")

    def test_exact_budget_and_unknown_focus(self):
        for full in (False, True):
            status, data = r.project(self.report, full)
            self.assertEqual(status, 0)
            self.assertEqual(r.project(self.report, full, budget=len(data)), (0, data))
            with self.assertRaisesRegex(ValueError, "budget"):
                r.project(self.report, full, budget=len(data) - 1)
        with self.assertRaisesRegex(ValueError, "unknown case"):
            r.project(self.report, focus="../cases.spx")

    def test_missing_lane_or_case_refused(self):
        rows = list(c.widths())
        for incomplete in ({}, {name: [] for name in r.LANES}):
            with self.assertRaisesRegex(ValueError, "missing lane"):
                r.compare(rows, incomplete)

    def test_repeated_reordered_or_truncated_transcript_refused(self):
        ids = ["a", "b"]
        a = b"a|ok|0\n"
        b = b"b|semaprax.convert.v1|1\n"
        self.assertEqual(r.transcript(ids, a + b), ["ok|0", c.CONVERT])
        for bad in (
            b + a,
            a + a,
            a,
            a + b + b,
            (a + b)[:-1],
            a + b"b|ok|9223372036854775808\n",
            a + b"b|ok|-0\n",
            a + b"b|semaprax.convert.v1|true\n",
        ):
            with self.assertRaises(ValueError):
                r.transcript(ids, bad)

    def test_interpreter_wrong_revision_or_selection_refused(self):
        payload = dict(
            function=dict(stable_id="a"),
            source=dict(revision="r"),
            arguments=[],
            outcome=dict(kind="returned", type="i64", value="7"),
        )
        self.assertEqual(r.interpreted(dict(payload=payload), "a", "r"), "ok|7")
        for stable, revision in [("b", "r"), ("a", "s")]:
            with self.assertRaisesRegex(ValueError, "selection"):
                r.interpreted(dict(payload=payload), stable, revision)


if __name__ == "__main__":
    unittest.main()
