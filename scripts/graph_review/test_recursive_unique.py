"""Opt-in recursive Copy-variant contract uniqueness checks."""

import importlib.util
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import verify_contracts as verify

HERE = Path(__file__).resolve().parent
SOURCE = (HERE / "variant-bit-countdown.spx").read_text()


@unittest.skipUnless(
    os.environ.get("SPX") and importlib.util.find_spec("z3"), "SPX and Z3 required"
)
class LiveRecursiveUnique(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.path = Path(work.name).resolve() / "countdown.spx"
        self.compiler = Path(os.environ["SPX"])

    def generate(self, source, induction=True):
        self.path.write_text(source)
        return verify.generate(
            self.compiler,
            self.path,
            variant_induction=induction,
            unique_result="clock.down",
        )

    def test_recursive_unique_and_cross_tag_ambiguity(self):
        report = self.generate(SOURCE)
        self.assertEqual(report["engine"], "variant_induction")
        self.assertEqual(report["status"], "proved")
        self.assertEqual(
            report["uniqueness"],
            {"id": "clock.down", "status": "unique", "witness": None},
        )
        raw = verify.review.encode(report)
        self.assertEqual(
            verify.render(report, False, verify.review.MAX_REPORT, raw), raw
        )
        changed = self.generate(SOURCE + "\n")
        with self.assertRaisesRegex(ValueError, "stale"):
            verify.render(changed, False, verify.review.MAX_REPORT, raw)
        with self.assertRaises(ValueError):
            self.generate(SOURCE, induction=False)

        ambiguous = SOURCE.replace(
            "Clock::Idle {} => false,", "Clock::Idle {} => true,"
        )
        self.assertNotEqual(ambiguous, SOURCE)
        report = self.generate(ambiguous)
        self.assertEqual(report["engine"], "variant_induction")
        self.assertEqual(report["status"], "refuted")
        decision = report["uniqueness"]
        self.assertEqual(
            (decision["id"], decision["status"]), ("clock.down", "ambiguous")
        )
        witness = decision["witness"]
        self.assertEqual(witness["args"][0]["case"], "clock.idle")
        self.assertEqual(
            {answer["case"] for answer in witness["answers"]},
            {"clock.idle", "clock.tick"},
        )
        tick = next(
            answer for answer in witness["answers"] if answer["case"] == "clock.tick"
        )
        self.assertEqual(tick["fields"]["clock.count"], "0")
        compact = json.loads(verify.render(report, True, 2048))
        self.assertEqual(compact["uniqueness"], decision)

    def test_invented_answer_or_input_fails_concrete_replay(self):
        import variant_unique

        # Induction succeeded. Tamper only with the extra query's model.
        # Each pair of slots is the constructor tag and count, respectively.
        for slots in (
            ["1", "0", "1", "0", "0", "0"],  # Idle cannot return Tick(0).
            ["0", "-1", "0", "0", "1", "0"],  # Tick(-1) violates requires.
        ):
            with (
                self.subTest(slots=slots),
                patch.object(variant_unique, "solve", return_value=("sat", slots)),
                self.assertRaisesRegex(ValueError, "unaccepted variant witness"),
            ):
                self.generate(SOURCE)

    def test_only_the_largest_count_admits_a_second_result(self):
        # The only witness would require over 9 quintillion recursive calls.
        # Neither the query nor its concrete contract replay executes down.
        source = (
            SOURCE.replace("i64_ushr(n, 1)", "n - 1")
            .replace("count: 9223372036854775807", "count: 64")
            .replace("r == 0 && match clock", "match clock")
            .replace(
                "count: a } => true",
                "count: a } => r == 0 || (a == 9223372036854775807 && r == 1)",
            )
        )
        report = self.generate(source)
        self.assertEqual(report["uniqueness"]["status"], "ambiguous")
        witness = report["uniqueness"]["witness"]
        self.assertEqual(witness["args"][0]["fields"]["clock.count"], str(2**63 - 1))
        self.assertEqual(
            {a["fields"]["clock.count"] for a in witness["answers"]}, {"0", "1"}
        )

    def test_unsafe_alternative_cannot_break_uniqueness(self):
        # Evaluating 1 / 0 is unsafe regardless of the solver's totalized value.
        source = SOURCE.replace(
            "r == 0 && match clock",
            "(r == 0 || (r == 1 && 1 / (r - 1) == -1)) && match clock",
        )
        report = self.generate(source)
        self.assertEqual(report["uniqueness"]["status"], "unique")
        # Reach the same division with the real base case. A failing
        # guarantee must block the pair query and replay the fault.
        broken = source.replace(
            "r == 0 || (r == 1 && 1 / (r - 1)", "r == 1 || (r == 0 && 1 / r"
        )
        failed = self.generate(broken)
        self.assertEqual(failed["status"], "refuted")
        self.assertEqual(failed["uniqueness"]["status"], "blocked")
        row = next(r for r in failed["functions"] if r["id"] == "clock.down")
        self.assertEqual(row["replay"]["failure"]["phase"], "ensures")
        self.assertEqual(row["replay"]["mode"], "interpreter_wrapper")

    def test_recursive_same_tag_ambiguity_blocked_and_unknown(self):
        loose = SOURCE.replace(
            "r == 0 && match clock", "r >= 0 && match clock"
        ).replace("ensures result == 0", "ensures result >= 0")
        self.assertNotEqual(loose, SOURCE)
        report = self.generate(loose)
        self.assertEqual(report["status"], "refuted")
        self.assertTrue(all(row["status"] == "proved" for row in report["functions"]))
        self.assertEqual(report["uniqueness"]["status"], "ambiguous")
        answers = report["uniqueness"]["witness"]["answers"]
        self.assertEqual(
            [answer["case"] for answer in answers], ["clock.tick", "clock.tick"]
        )
        self.assertNotEqual(
            answers[0]["fields"]["clock.count"], answers[1]["fields"]["clock.count"]
        )

        blocked = self.generate(SOURCE.replace("i64_ushr(n, 1)", "i64_ushr(n, 0)"))
        self.assertEqual(blocked["status"], "incomplete")
        self.assertEqual(
            blocked["uniqueness"],
            {"id": "clock.down", "status": "blocked", "witness": None},
        )
        import variant_unique

        with patch.object(variant_unique, "solve", return_value=("unknown", None)):
            unknown = self.generate(SOURCE)
        self.assertEqual(unknown["status"], "incomplete")
        self.assertEqual(
            unknown["uniqueness"],
            {"id": "clock.down", "status": "unknown", "witness": None},
        )
        self.assertTrue(all(row["status"] == "proved" for row in unknown["functions"]))


if __name__ == "__main__":
    unittest.main()
