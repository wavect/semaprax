"""Opt-in live CLI checks for multi-field Web action contracts."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
FIXTURE = (HERE / "../../examples/request-web/stock.spx").resolve()
COMPILER = os.environ.get("SPX_ACTION_COMPILER")


@unittest.skipUnless(
    COMPILER and Path(COMPILER).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX_ACTION_COMPILER and Z3 required",
)
class LiveActionRecords(unittest.TestCase):
    def test_record_uniqueness_and_checked_failures(self):
        source = FIXTURE.read_text()
        clause = "    ensures result.empty == (result.available == 0)\n"
        initializer = "empty: available == input_units"
        self.assertIn(clause, source)
        self.assertIn(initializer, source)
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            path, receipt = root / "stock.spx", root / "full.json"

            def run(text, code, *extra):
                path.write_text(text)
                proc = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        str(HERE / "verify_actions.py"),
                        "--source",
                        str(path),
                        "--compiler",
                        COMPILER,
                        "--scratch",
                        str(root),
                        "--action",
                        "stock.reserve",
                        *map(str, extra),
                    ],
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(
                    proc.returncode, code, (proc.stderr, proc.stdout[-900:])
                )
                if "--explain" in extra:
                    return proc.stdout.decode()
                return proc.stdout, json.loads(proc.stdout)

            raw, report = run(source, 0)
            self.assertEqual(report["status"], "proved")
            self.assertEqual(report["functions"][0]["uniqueness"]["status"], "unique")
            receipt.write_bytes(raw)
            replay, _ = run(source, 0, "--verify", receipt)
            self.assertEqual(replay, raw)

            weak = source.replace(clause, "", 1)
            _, report = run(weak, 3)
            self.assertEqual(report["status"], "ambiguous")
            witness = report["functions"][0]["uniqueness"]["witness"]
            answers = witness["answers"]
            self.assertEqual(len(answers), 2)
            self.assertTrue(
                all(
                    set(answer) == {"available", "reserved", "empty"}
                    for answer in answers
                )
            )
            self.assertEqual(
                {str(answer["empty"]).lower() for answer in answers}, {"false", "true"}
            )
            self.assertEqual(answers[0]["available"], answers[1]["available"])
            self.assertEqual(answers[0]["reserved"], answers[1]["reserved"])
            explanation = run(weak, 3, "--explain")
            self.assertIn("empty=false", explanation)
            self.assertIn("empty=true", explanation)

            # Each field would be fixed if the other were held still.
            # The only alternative changes both coordinates at once.
            coupled = source.replace(
                "ensures result.available == available - input_units",
                "requires available <= 2 && input_units == 1\n"
                "    ensures result.available == 0 || result.available == 1",
            )
            _, report = run(coupled, 3)
            pair = report["functions"][0]["uniqueness"]["witness"]["answers"]
            self.assertEqual(
                {(r["available"], r["empty"]) for r in pair},
                {("0", "true"), ("1", "false")},
            )

            wrong = source.replace(initializer, "empty: false", 1)
            _, report = run(wrong, 3)
            self.assertEqual(report["status"], "refuted")
            failure = report["functions"][0]["obligations"][-1]
            self.assertEqual(failure["phase"], "ensures")
            self.assertEqual(failure["replay"]["failure"]["phase"], "ensures")
            explanation = run(wrong, 3, "--explain")
            self.assertIn("ensures #3", explanation)
            self.assertIn("false == true", explanation)

            overflow = weak.replace(initializer, "empty: available + 1 == 0", 1)
            _, report = run(overflow, 3)
            self.assertEqual(report["status"], "refuted")
            failures = [
                o
                for o in report["functions"][0]["obligations"]
                if o["status"] == "refuted"
            ]
            self.assertEqual(len(failures), 1)
            replay = failures[0]["replay"]
            self.assertEqual(replay["failure"]["phase"], "body")
            self.assertEqual(replay["failure"]["initializer"], "empty")
            self.assertEqual(replay["status"]["domain_id"], "semaprax.arithmetic.v1")
            self.assertNotIn(" == ", run(overflow, 3, "--explain"))

            nested = weak.replace(initializer, "empty: checked(input_units)", 1)
            nested += '\n@id("stock.checked")\nfn checked(n: i64) -> bool { 1 / (n - n) == 0 }\n'
            explanation = run(nested, 3, "--explain")
            self.assertIn("while computing empty", explanation)
            self.assertNotIn(" == ", explanation)

            # Both initializers fail at the same input. Declaration order
            # would report reserved first, contrary to source evaluation.
            both = overflow.replace(
                "requires reserved <= 9223372036854775807 - input_units",
                "requires reserved == 9223372036854775807 && available == reserved",
            )
            self.assertIn("while computing empty", run(both, 3, "--explain"))


if __name__ == "__main__":
    unittest.main()
