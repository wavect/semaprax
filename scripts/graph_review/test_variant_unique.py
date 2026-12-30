"""Opt-in live variant-result uniqueness and receipt checks."""

import importlib.util
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import json

import verify_contracts as verify

HERE = Path(__file__).resolve().parent
SOURCE = (HERE / "variant-calls.spx").read_text()


@unittest.skipUnless(
    os.environ.get("SPX") and importlib.util.find_spec("z3"), "SPX and Z3 required"
)
class LiveVariantUnique(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.path = Path(work.name).resolve() / "choice.spx"
        self.compiler = Path(os.environ["SPX"])

    def generate(self, source, target="choice.make"):
        self.path.write_text(source)
        return verify.generate(self.compiler, self.path, unique_result=target)

    def test_variant_unique_precise_and_original_ambiguity(self):
        ambiguous = self.generate(SOURCE)
        self.assertEqual(ambiguous["status"], "refuted")
        result = ambiguous["uniqueness"]
        self.assertEqual((result["id"], result["status"]), ("choice.make", "ambiguous"))
        witness = result["witness"]
        self.assertEqual(witness["args"], ["0"])
        self.assertNotEqual(witness["actual"]["case"], witness["alternative"]["case"])
        self.assertEqual(
            {witness["actual"]["case"], witness["alternative"]["case"]},
            {"choice.some", "choice.none"},
        )

        precise = SOURCE.replace(
            "n == x, Choice::None", "n == x && x != 0, Choice::None"
        )
        report = self.generate(precise)
        self.assertEqual(report["status"], "proved")
        self.assertEqual(
            report["uniqueness"],
            {"id": "choice.make", "status": "unique", "witness": None},
        )
        raw = verify.review.encode(report)
        self.assertEqual(
            verify.render(report, False, verify.review.MAX_REPORT, raw), raw
        )
        changed = self.generate(precise + "\n")
        with self.assertRaisesRegex(ValueError, "stale"):
            verify.render(changed, False, verify.review.MAX_REPORT, raw)
        verdict = verify.render(
            report, False, verify.review.MAX_REPORT, raw, verdict=True
        )
        with self.assertRaisesRegex(ValueError, "stale"):
            verify.render(report, False, verify.review.MAX_REPORT, verdict)

    def test_unknown_does_not_establish_uniqueness(self):
        import variant_unique

        # Scope the injected unknown to the uniqueness query alone.
        with patch.object(variant_unique, "solve", return_value=("unknown", None)):
            report = self.generate(SOURCE)
        self.assertEqual(report["status"], "incomplete")
        self.assertEqual(report["uniqueness"]["status"], "unknown")
        self.assertIsNone(report["uniqueness"]["witness"])
        self.assertTrue(all(f["status"] == "proved" for f in report["functions"]))

    def test_inactive_fields_cannot_distinguish_none(self):
        source = SOURCE.replace(
            "n == x, Choice::None", "n == x && x != 0, Choice::None"
        )
        report = self.generate(source)
        compact = json.loads(verify.render(report, True, 2048))
        self.assertEqual(compact["uniqueness"], report["uniqueness"])
        self.assertEqual(compact["uniqueness"]["status"], "unique")

    def test_replay_rejects_same_tag_and_inadmissible_alternative(self):
        import variant_calls
        import variant_unique_replay

        raw, _ = verify.review.compile_snapshot(self.compiler, SOURCE.encode())
        graph = verify.review.decode(raw)
        profile = variant_calls.profile(graph)
        nodes, _ = verify.call_inventory.inventory(
            graph, variants=True, variant_calls=True
        )
        for proposal in [
            dict(variant="choice.type", case="choice.none", fields={}),
            dict(
                variant="choice.type", case="choice.some", fields={"choice.value": "1"}
            ),
        ]:
            with self.subTest(proposal=proposal), self.assertRaises(ValueError):
                variant_unique_replay.replay(
                    profile, nodes, "choice.make", ["0"], proposal
                )

    def test_variant_same_tag_payload_ambiguity_and_blocked_module(self):
        loose = SOURCE.replace(
            "fn make(x: i64) -> Choice\n    ensures match result { Choice::Some { value: n } => n == x, Choice::None {} => x == 0, }",
            "fn make(x: i64) -> Choice\n    requires x >= 0\n    ensures match result { Choice::Some { value: n } => n >= 0, Choice::None {} => false, }",
        ).replace(
            "if x == 0 { Choice::None {} } else { Choice::Some { value: x } }",
            "Choice::Some { value: x }",
        )
        self.assertNotEqual(loose, SOURCE)
        result = self.generate(loose)
        self.assertEqual(result["status"], "refuted")
        witness = result["uniqueness"]["witness"]
        self.assertEqual(result["uniqueness"]["status"], "ambiguous")
        self.assertEqual(witness["actual"]["case"], "choice.some")
        self.assertEqual(witness["alternative"]["case"], "choice.some")
        self.assertNotEqual(
            witness["actual"]["fields"], witness["alternative"]["fields"]
        )

        blocked = self.generate(SOURCE.replace("n < 0 => n", "n < 0 => 0"))
        self.assertNotEqual(blocked["status"], "proved")
        self.assertEqual(
            blocked["uniqueness"],
            {"id": "choice.make", "status": "blocked", "witness": None},
        )
        for target in ("choice.step", "choice.missing"):
            with self.subTest(target=target), self.assertRaises(ValueError):
                self.generate(SOURCE, target)


if __name__ == "__main__":
    unittest.main()
