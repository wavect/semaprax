"""Opt-in live uniqueness checks for record-parameter contracts."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
COMPILER = os.environ.get("SPX")
SOURCE = """module classify;
@id("classify.policy") record Policy {
    @id("classify.count") count: i64,
    @id("classify.enabled") enabled: bool,
}
@id("classify.check") fn check(p: Policy) -> bool
    ensures result == (p.enabled && p.count > 0)
{ p.enabled && p.count > 0 }
@id("app.main") fn main() -> i64 { 0 }
"""


@unittest.skipUnless(
    COMPILER and Path(COMPILER).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and Z3 required",
)
class LiveRecordUnique(unittest.TestCase):
    def test_exact_ambiguous_blocked_and_checked_alternatives(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            path, receipt = root / "input.spx", root / "full.json"

            def run(source, code, *extra):
                path.write_text(source)
                proc = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        str(HERE / "verify_contracts.py"),
                        "--record-contracts",
                        "--source",
                        str(path),
                        "--compiler",
                        COMPILER,
                        "--scratch",
                        str(root),
                        "--unique-result",
                        "classify.check",
                        *map(str, extra),
                    ],
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(
                    proc.returncode, code, (proc.stderr, proc.stdout[-900:])
                )
                if code == 2:
                    self.assertEqual(proc.stdout, b"")
                    return proc.stdout, None
                return proc.stdout, json.loads(proc.stdout)

            raw, report = run(SOURCE, 0)
            self.assertEqual(report["status"], "proved")
            self.assertEqual(
                report["uniqueness"],
                {"id": "classify.check", "status": "unique", "witness": None},
            )
            receipt.write_bytes(raw)
            self.assertEqual(run(SOURCE, 0, "--verify", receipt)[0], raw)
            _, verdict = run(
                SOURCE, 0, "--verify", receipt, "--verdict", "--max-bytes", "512"
            )
            self.assertEqual(verdict["status"], "proved")
            run(SOURCE + "\n", 2, "--verify", receipt)

            weak = SOURCE.replace(
                "result == (p.enabled && p.count > 0)", "result == result"
            )
            _, ambiguous = run(weak, 3)
            self.assertEqual(ambiguous["status"], "refuted")
            self.assertEqual(ambiguous["functions"][0]["status"], "proved")
            decision = ambiguous["uniqueness"]
            self.assertEqual(
                (decision["id"], decision["status"]), ("classify.check", "ambiguous")
            )
            witness = decision["witness"]
            self.assertEqual(len(witness["args"]), 1)
            self.assertTrue(witness["args"][0].startswith("Policy { "))
            self.assertEqual(set(witness["answers"]), {"false", "true"})

            signed = (
                SOURCE.replace("-> bool", "-> i64")
                .replace("result == (p.enabled && p.count > 0)", "result >= 0")
                .replace("{ p.enabled && p.count > 0 }", "{ 0 }")
            )
            _, ambiguous = run(signed, 3)
            self.assertEqual(ambiguous["uniqueness"]["status"], "ambiguous")
            answers = ambiguous["uniqueness"]["witness"]["answers"]
            self.assertEqual(len(answers), 2)
            self.assertTrue(all(isinstance(value, str) for value in answers))
            self.assertNotEqual(*answers)

            empty = SOURCE.replace(
                "    ensures result", "    requires false\n    ensures result", 1
            )
            _, blocked = run(empty, 4)
            self.assertEqual(
                blocked["uniqueness"],
                {"id": "classify.check", "status": "blocked", "witness": None},
            )
            checked = signed.replace("result >= 0", "result + 1 == 1")
            _, unique = run(checked, 0)
            self.assertEqual(unique["uniqueness"]["status"], "unique")
            self.assertIsNone(unique["uniqueness"]["witness"])
            # MAX + 1 would satisfy the mathematical inequality, but
            # evaluating it as a checked signed expression aborts.
            unsafe = signed.replace(
                "result >= 0", "result == 0 || result + 1 > 9223372036854775807"
            )
            self.assertEqual(run(unsafe, 0)[1]["uniqueness"]["status"], "unique")
            wrong = SOURCE.replace("{ p.enabled && p.count > 0 }", "{ false }")
            self.assertEqual(run(wrong, 3)[1]["uniqueness"]["status"], "blocked")

    def test_tuple_uniqueness_and_stale_receipt(self):
        source = """module pairs;
@id("pairs.reverse") fn reverse(t:(i64,bool))->(bool,i64)
    ensures result.0 == t.1
    ensures result.1 == t.0
{ let (a, b) = t; (b, a) }
@id("app.main") fn main()->i64 { 0 }
"""
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            path, receipt = root / "input.spx", root / "receipt.json"

            def run(text, code, *extra):
                path.write_text(text)
                result = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        str(HERE / "verify_contracts.py"),
                        "--record-contracts",
                        "--source",
                        str(path),
                        "--compiler",
                        COMPILER,
                        "--scratch",
                        str(root),
                        "--unique-result",
                        "pairs.reverse",
                        *map(str, extra),
                    ],
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(
                    result.returncode, code, (result.stderr, result.stdout[-900:])
                )
                return result.stdout, json.loads(
                    result.stdout
                ) if result.stdout else None

            raw, exact = run(source, 0)
            self.assertEqual(exact["uniqueness"]["status"], "unique")
            receipt.write_bytes(raw)
            self.assertEqual(run(source, 0, "--verify", receipt)[0], raw)
            weak = source.replace("    ensures result.1 == t.0\n", "")
            _, result = run(weak, 3)
            witness = result["uniqueness"]["witness"]
            self.assertEqual(result["uniqueness"]["status"], "ambiguous")
            self.assertEqual(len(witness["answers"]), 2)
            self.assertNotEqual(witness["answers"][0], witness["answers"][1])
            self.assertEqual(len(witness["differing_fields"]), 1)
            self.assertTrue(
                witness["differing_fields"][0].endswith(".tuple_bool_i64.second")
            )
            self.assertEqual(
                witness["answers"][0]["fields"][0], witness["answers"][1]["fields"][0]
            )
            run(weak, 2, "--verify", receipt)


if __name__ == "__main__":
    unittest.main()
