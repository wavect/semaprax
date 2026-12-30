"""Opt-in live variant induction with checked word shifts."""

import importlib.util
import os
from pathlib import Path
import tempfile
import unittest

import verify_contracts as verify

HERE = Path(__file__).resolve().parent


@unittest.skipUnless(
    os.environ.get("SPX") and importlib.util.find_spec("z3"), "SPX and Z3 required"
)
class LiveVariantWordInduction(unittest.TestCase):
    def test_variant_shift_descent_and_conversion_replay(self):
        source = (HERE / "variant-bit-countdown.spx").read_text()
        with tempfile.TemporaryDirectory() as work:
            path = Path(work).resolve() / "shift.spx"

            def run(text):
                path.write_text(text)
                return verify.generate(
                    Path(os.environ["SPX"]), path, variant_induction=True
                )

            report = run(source)
            self.assertEqual(report["engine"], "variant_induction")
            self.assertEqual(report["status"], "proved")
            down = next(r for r in report["functions"] if r["id"] == "clock.down")
            self.assertTrue(
                any(
                    o["phase"] == "decrease"
                    and o["status"] == "proved"
                    and o["reason"] == "strict descent"
                    for o in down["obligations"]
                )
            )

            stalled = run(source.replace("i64_ushr(n, 1)", "i64_ushr(n, 0)"))
            self.assertEqual(stalled["status"], "incomplete")
            down = next(r for r in stalled["functions"] if r["id"] == "clock.down")
            self.assertTrue(
                any(o["reason"] == "rank rejected" for o in down["obligations"])
            )
            self.assertNotIn("replay", down)

            failed = run(source.replace("i64_ushr(n, 1)", "i64_ushr(n, 64)"))
            self.assertEqual(failed["status"], "refuted")
            down = next(r for r in failed["functions"] if r["id"] == "clock.down")
            self.assertEqual(down["replay"]["mode"], "interpreter_wrapper")
            self.assertEqual(
                down["replay"]["status"]["domain_id"], "semaprax.convert.v1"
            )
            self.assertEqual(down["replay"]["status"]["code"], 1)


if __name__ == "__main__":
    unittest.main()
