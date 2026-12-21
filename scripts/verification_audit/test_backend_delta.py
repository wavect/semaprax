"""Control the agreement boundary separately from the installed toolchain tests."""

from collections import Counter
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import backend_delta as d


def direct(kind, value="true"):
    outcome = dict(kind=kind, type="bool", value=value)
    return dict(kind=kind, evidence=dict(outcome=outcome, site=None))


def lanes(result):
    return {name: dict(status="observed", outcome=result) for name in d.matrix.b.LANES}


class Controls(unittest.TestCase):
    def test_compare_to_direct_even_when_wrappers_agree(self):
        observations = lanes({"returned": "1"})
        self.assertEqual(d.agreement(direct("returned"), observations), "matched")
        self.assertEqual(
            d.agreement(direct("returned", "false"), observations), "disagreement"
        )
        self.assertEqual(d.agreement(direct("runtime"), observations), "incomplete")
        observations["wasm"] = {"status": "missing"}
        self.assertEqual(d.agreement(direct("returned"), observations), "incomplete")
        observations.pop("wasm")
        self.assertEqual(d.agreement(direct("returned"), observations), "incomplete")
        observations["wasm"] = {"status": "observed", "outcome": {"returned": "0"}}
        self.assertEqual(d.agreement(direct("returned"), observations), "disagreement")
        self.assertEqual(
            d.agreement(direct("ensures"), lanes({"failure": "requires"})),
            "disagreement",
        )

    def test_no_pass_on_empty_or_sampled_review(self):
        for result in d.PASS:
            for counts, complete in (
                (Counter(), True),
                (Counter(matched=1), False),
                (Counter(matched=1, incomplete=1), True),
            ):
                self.assertEqual(d.verdict(result, counts, complete), "incomplete")
        self.assertEqual(
            d.verdict("masked_failure", Counter(matched=2), False), "masked_failure"
        )
        self.assertEqual(
            d.verdict("repaired", Counter(matched=1, disagreement=1), True),
            "disagreement",
        )

    def test_brief_keeps_lane_conflict_ahead_of_other_examples(self):
        rows = []
        runs = []
        for i in range(11):
            arg = [str(i)]
            rows.append(
                dict(
                    arguments=arg,
                    change="changed_result",
                    before=direct("returned"),
                    after=direct("returned", "false"),
                )
            )
            runs.append(
                dict(
                    arguments=arg,
                    before=dict(agreement="matched"),
                    after=dict(agreement="matched"),
                )
            )
        runs[-1]["after"] = dict(
            agreement="disagreement", lanes=lanes({"returned": "1"})
        )
        report = dict(
            comparison=dict(
                rows=rows, decision="changed_result", counts={}, function="f", cases=11
            ),
            observations={},
            providers={},
            decision="disagreement",
            strength=3,
            executions=runs,
        )
        wire = d.review.encode(report)
        full = json.loads(d.brief(report, wire, 10000))
        self.assertEqual(full["examples"][0]["arguments"], ["10"])
        full["examples"] = full["examples"][:1]
        full["omitted"] = 10
        single = d.review.encode(full)
        self.assertEqual(single, d.brief(report, wire, len(single)))
        minimum = d.brief(report, wire, len(single) - 1)
        self.assertEqual(json.loads(minimum)["omitted"], 11)
        with self.assertRaisesRegex(ValueError, "budget"):
            d.brief(report, wire, len(minimum) - 1)


SOURCE = """module sample;

@id("sample.edge")
fn edge(x: i64) -> i64
    requires x >= 0
    requires x <= 1
    ensures result == x
{
    if x == 1 { x + 1 } else { x }
}
"""


@unittest.skipUnless(
    all(os.environ.get(k) for k in ("SPX", "CLANG", "NODE")), "explicit tools required"
)
class Installed(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name)
        self.before = self.work / "before.spx"
        self.after = self.work / "after.spx"
        self.before.write_text(SOURCE)
        self.after.write_text(SOURCE.replace("x + 1", "x"))

    def invoke(self, exit_code, *extra):
        cmd = [
            sys.executable,
            "-I",
            "-B",
            d.__file__,
            "--compiler",
            os.environ["SPX"],
            "--clang",
            os.environ["CLANG"],
            "--node",
            os.environ["NODE"],
            "--before",
            self.before,
            "--after",
            self.after,
            "--scratch",
            self.work,
            "--function",
            "sample.edge",
            "--max-cases",
            "2",
            "--strict",
            *extra,
        ]
        initial = self.before.read_bytes(), self.after.read_bytes()
        result = subprocess.run(cmd, capture_output=True, timeout=240)
        self.assertEqual(result.returncode, exit_code, result.stderr)
        self.assertEqual((self.before.read_bytes(), self.after.read_bytes()), initial)
        if exit_code == 2:
            self.assertFalse(result.stdout)
            self.assertIn(b"evidence mismatch", result.stderr)
            return
        self.assertFalse(result.stderr)
        report = json.loads(result.stdout)
        self.assertEqual(d.review.encode(report), result.stdout)
        return report

    def test_repair_replay_and_mask(self):
        fixed = self.invoke(0)
        self.assertEqual(fixed["decision"], "repaired")
        self.assertEqual(
            fixed["observations"], dict(matched=4, incomplete=0, disagreement=0)
        )
        receipt = self.work / "receipt"
        wire = d.review.encode(fixed)
        receipt.write_bytes(wire)
        replay = ("--verify", receipt, "--max-bytes", "2048")
        self.assertEqual(
            self.invoke(0, *replay), json.loads(d.brief(fixed, wire, 2048))
        )
        self.after.write_text(SOURCE.replace("x <= 1", "x <= 0"))
        self.invoke(2, *replay)
        masked = self.invoke(1)
        self.assertEqual(masked["decision"], "masked_failure")
        self.assertEqual(masked["observations"]["matched"], 4)
        failing = next(r for r in masked["executions"] if r["arguments"] == ["1"])
        for side, phase in (("before", "ensures"), ("after", "requires")):
            self.assertEqual(failing[side]["lanes"], lanes({"failure": phase}))
        self.assertEqual(
            sorted(self.work.iterdir()), sorted([self.before, self.after, receipt])
        )

    def test_weaker_clause_does_not_repair_a_wrong_result(self):
        self.after.write_text(SOURCE.replace("result == x", "result >= x"))
        report = self.invoke(1)
        self.assertEqual(report["decision"], "original_violation")
        self.assertEqual(report["observations"]["matched"], 4)

    def test_unchanged_results_do_not_certify_an_edited_contract(self):
        # Use the same body and replace only the postcondition.
        self.before.write_text(SOURCE.replace("x + 1", "x"))
        self.after.write_text(
            self.before.read_text().replace("result == x", "result >= x")
        )
        report = self.invoke(1, "--challenge-results", "24")
        self.assertEqual(report["decision"], "weakened")
        self.assertEqual(report["comparison"]["counts"]["same_return"], 2)
        wire = d.review.encode(report)
        example = json.loads(d.brief(report, wire, 2048))["examples"][0]
        self.assertEqual(example["change"], "new_permission")
        self.assertEqual(example["before"]["status"], "rejected")
        self.assertEqual(example["after"]["status"], "accepted")
        receipt = self.work / "receipt"
        receipt.write_bytes(wire)
        self.invoke(2, "--verify", receipt, "--challenge-results", "25")
        self.after.write_bytes(self.before.read_bytes())
        self.assertEqual(
            self.invoke(1, "--challenge-results", "1")["decision"], "incomplete"
        )


if __name__ == "__main__":
    unittest.main()
