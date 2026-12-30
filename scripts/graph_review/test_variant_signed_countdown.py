"""Opt-in real-compiler checks for signed non-rank variant payloads."""

import importlib.util
import os
from pathlib import Path
import tempfile
import unittest

import verify_contracts as verify

HERE = Path(__file__).resolve().parent
SPX = os.environ.get("SPX")


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and local z3-solver required",
)
class LiveVariantSignedCountdown(unittest.TestCase):
    def test_selected_payload_rank_uniqueness_and_wrong_body(self):
        original = (HERE / "variant-signed-countdown.spx").read_bytes()
        needle = (
            b"Clock::Tick { count: n, data: d } => Clock::Tick { count: n, data: d },"
        )
        self.assertEqual(original.count(needle), 1)
        changed = original.replace(
            needle, needle.replace(b"data: d },", b"data: 0 },"), 1
        )
        with tempfile.TemporaryDirectory() as name:
            source = Path(name).resolve() / "countdown.spx"
            source.write_bytes(original)
            selected = verify.generate(
                Path(SPX),
                source,
                variant_induction=True,
                variant_rank_prefix=1,
                unique_result="clock.down",
            )
            self.assertEqual(selected["status"], "proved")
            self.assertEqual(selected["engine"], "variant_induction")
            self.assertEqual(selected["uniqueness"]["id"], "clock.down")
            self.assertEqual(selected["uniqueness"]["status"], "unique")
            self.assertIsNone(selected["uniqueness"]["witness"])
            row = next(r for r in selected["functions"] if r["id"] == "clock.down")
            self.assertEqual(row["status"], "proved")
            full_rank = verify.generate(Path(SPX), source, variant_induction=True)
            self.assertEqual(full_rank["status"], "incomplete")
            source.write_bytes(changed)
            bad = verify.generate(
                Path(SPX), source, variant_induction=True, variant_rank_prefix=1
            )
            self.assertEqual(bad["status"], "refuted")
            row = next(r for r in bad["functions"] if r["id"] == "clock.down")
            self.assertEqual(row["status"], "refuted")
            self.assertEqual(row["replay"]["failure"]["phase"], "ensures")
            self.assertEqual(row["replay"]["mode"], "interpreter_wrapper")
            self.assertEqual(row["replay"]["status"]["code"], 2)


if __name__ == "__main__":
    unittest.main()
