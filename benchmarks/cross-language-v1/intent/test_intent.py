"""Verify the paired contract observations offline with the pinned vocabularies."""

import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).parent.resolve()))
import study as s
import editor_history


class IntentComparison(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        raw = (s.HERE / "intent.json").read_bytes()
        if (
            s.c.digest(raw)
            != "sha256:35a59f914155787903234e4c3e1c42a09b068adff683d4c38a2cf8921d9c102f"
        ):
            raise ValueError("archive drift")
        cls.archive = json.loads(raw)
        cls.rows = cls.archive["cases"]
        cls.enc = s.c.encoders()

    def test_pins(self):
        self.assertEqual(self.archive["schema"], "semaprax.intent-study.v1")
        self.assertEqual(set(self.rows), set(s.CASES))
        tools = self.archive["tools"]
        self.assertEqual(tools["upstream"], s.UPSTREAM)
        self.assertEqual(
            tools["compiler"], self.archive["history"]["tools"]["compiler"]
        )
        self.assertEqual(
            set(tools["drivers"]), {"history.py", "study.py", "step.intent", "step.spx"}
        )
        for path, sha in tools["drivers"].items():
            self.assertEqual(sha, s.c.digest((s.HERE / path).read_bytes()))
        for path, sha in editor_history.current_drivers(
            self, self.archive["history"]["tools"]["drivers"]
        ).items():
            self.assertEqual(sha, s.c.digest((s.c.ROOT / path).read_bytes()))

    def test_repair_and_guards(self):
        for key, row in self.rows.items():
            previous = row["spx"]
            self.assertEqual(
                (previous["default_cases"], previous["default_filtered"]), (64, 64)
            )
            receipt = previous["receipt"]
            self.assertEqual(receipt["stable_id"], s.ID)
            self.assertEqual(receipt["authority"], "none")
            self.assertEqual(
                receipt["total"], {"empty": "0", "exclude": "2"}.get(key, "3")
            )
            self.assertEqual(
                receipt["attempted"],
                {"empty": 0, "exclude": 2, "faulty": 1}.get(key, 3),
            )
            self.assertEqual(
                receipt["passed"], {"empty": 0, "exclude": 2, "faulty": 0}.get(key, 3)
            )
            self.assertEqual(receipt["complete"], key not in {"faulty", "empty"})
            self.assertEqual(
                previous["strict_exit"], {"faulty": 3, "empty": 4}.get(key, 0)
            )
            self.assertEqual(
                previous["verdict"]["outcome"],
                {"faulty": "counterexample", "empty": "empty_domain"}.get(
                    key, "complete"
                ),
            )
        failure = self.rows["faulty"]["spx"]
        detail = failure["receipt"]["observation"]
        self.assertEqual(detail["ensures_index"], 1)
        self.assertEqual(
            detail["reduced"],
            dict(arguments=[dict(name="x", value="40001")], result="40001"),
        )
        self.assertEqual(detail["reduced"], failure["verdict"]["witness"])
        self.assertEqual(
            self.rows["exclude"]["spx"]["receipt"]["domains"][0]["excluded"], ["40002"]
        )

    def test_execution_and_solver_are_separate(self):
        for key, row in self.rows.items():
            intent = row["intent"]
            self.assertEqual(intent["verify_exit"], int(key != "empty"))
            for language in ("spx", "intent"):
                self.assertEqual(
                    row[language]["execution_exit"],
                    int(key not in ("repaired", "intersect")),
                )
            self.assertEqual(
                intent["bounds"],
                {"empty": [40001, 40011], "intersect": [39998, 40005]}.get(
                    key, [40001, 40003]
                ),
            )
            self.assertEqual(
                intent["verified"],
                {"empty": 4, "intersect": 4, "exclude": 3}.get(key, 2),
            )
            self.assertEqual(intent["unverified"], 0 if key == "empty" else 2)
            self.assertEqual(
                intent["aggregate"],
                dict(
                    requires="VERIFIED",
                    ensures="VERIFIED" if key == "empty" else "UNVERIFIED",
                ),
            )
            outcome = row["spx"]["execution"]
            if key in ("repaired", "intersect"):
                self.assertEqual(intent["execution"], "returned")
                self.assertEqual(
                    outcome, dict(kind="returned", type="i64", value="40003")
                )
            else:
                self.assertEqual(
                    intent["execution"],
                    "postcondition" if key == "faulty" else "precondition",
                )
                self.assertEqual(outcome["status"]["code"], 2 if key == "faulty" else 1)

    def test_exact_costs_and_evidence(self):
        for key, row in self.rows.items():
            for language, source in zip(("intent", "spx"), s.inputs(key), strict=True):
                self.assertEqual(
                    s.c.measure(source, self.enc), row["sources"][language]
                )
            spx = row["spx"]
            for field, measurement in (("receipt", "guided"), ("verdict", "brief")):
                self.assertEqual(
                    s.c.measure(s.encode(spx[field]), self.enc), spx[measurement]
                )
            self.assertEqual(spx["verdict"]["evidence"], spx["guided"]["sha256"])
            for cost in ("bytes", *self.enc):
                self.assertLess(spx["brief"][cost], spx["guided"][cost])

    def test_selective_recovery_cost(self):
        for encoding, expected in (
            ("o200k_base", (1188, 437, 732)),
            ("cl100k_base", (1165, 430, 718)),
        ):
            reports = [r["spx"] for r in self.rows.values()]
            full = sum(r["guided"][encoding] for r in reports)
            brief = sum(r["brief"][encoding] for r in reports)
            expanded = brief + sum(
                r["guided"][encoding]
                for r in reports
                if r["verdict"]["outcome"] == "counterexample"
            )
            self.assertEqual((full, brief, expanded), expected)
            self.assertLess(expanded, full)
            self.assertGreater(brief + full, full)

    def test_coverage_and_minimum_class(self):
        goals = self.archive["goals"]
        self.assertEqual(
            goals["selectors"],
            [
                dict(
                    declaration_id=s.ID,
                    kind=k,
                    index=i,
                    minimum_class="runtime_guarded",
                )
                for k in ("precondition", "postcondition")
                for i in range(2)
            ],
        )
        for k, passed, status, count, missing in [
            ("full", True, "satisfied", 4, 0),
            ("partial", False, "satisfied", 3, 1),
            ("stale", False, "stale", 4, 4),
            ("strong", False, "unmet", 4, 0),
        ]:
            self.assertIs(goals[k]["passed"], passed)
            self.assertEqual(goals[k]["statuses"], [status] * count)
            self.assertEqual(goals[k]["unlinked"], missing)
