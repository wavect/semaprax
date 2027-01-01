"""Opt-in live CLI checks of local record-contract proofs."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
FIXTURES = (HERE / "../../benchmarks/cross-language-v1/ailang").resolve()
COMPILER = os.environ.get("SPX")


@unittest.skipUnless(
    COMPILER and Path(COMPILER).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and Z3 required",
)
class LiveRecordContracts(unittest.TestCase):
    def test_examples_repairs_and_receipt(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            path, receipt = root / "input.spx", root / "full.json"

            def run(source, codes, *extra):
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
                        *map(str, extra),
                    ],
                    capture_output=True,
                    timeout=120,
                )
                self.assertIn(proc.returncode, codes, (proc.stderr, proc.stdout[-900:]))
                if proc.returncode == 2:
                    self.assertEqual(proc.stdout, b"")
                    return proc.stdout, None
                return proc.stdout, json.loads(proc.stdout)

            for filename, target, old, new in [
                (
                    "permissions.spx",
                    "permissions.faulty",
                    "!(first && second && p.admin)",
                    "true",
                ),
                (
                    "record_fields.spx",
                    "record_fields.dropped",
                    "if string_len(text) == 0 && !active { 0 } else { 1 }",
                    "1",
                ),
            ]:
                with self.subTest(filename=filename):
                    source = (FIXTURES / filename).read_text()
                    self.assertIn(old, source)
                    _, failed = run(source, (3,))
                    self.assertEqual(failed["status"], "refuted")
                    row = next(
                        row for row in failed["functions"] if row["id"] == target
                    )
                    self.assertEqual(row["status"], "refuted")
                    self.assertEqual(failed["scope"]["excluded"], ["app.main"])
                    self.assertEqual(failed["authority"], "none")
                    expected = (
                        "Policy { primary: Some(true), backup: Some(true), admin: true }"
                        if filename == "permissions.spx"
                        else 'D { title: Some(""), count: None, active: false }'
                    )
                    self.assertEqual(row["witness"]["argument"], expected)
                    replay = row["witness"]["replay"]
                    self.assertEqual(replay["status"]["code"], 2)
                    self.assertIn("ensures.0", replay["clause"])
                    self.assertEqual(
                        [r["status"] for r in failed["functions"]],
                        ["proved", "refuted"],
                    )
                    fixed = source.replace(old, new, 1)
                    raw, proved = run(fixed, (0,))
                    self.assertEqual(proved["status"], "proved")
                    self.assertEqual(
                        next(row for row in proved["functions"] if row["id"] == target)[
                            "status"
                        ],
                        "proved",
                    )
                    receipt.write_bytes(raw)
                    self.assertEqual(run(fixed, (0,), "--verify", receipt)[0], raw)
                    run(fixed + "\n", (2,), "--verify", receipt)

            signed = """module record_contracts;
@id("r.type") record Item { @id("r.count") count: i64, }
@id("r.classify") fn classify(item: Item) -> i64
    ensures result >= 0
{
    if item.count < 0 { 0 } else { item.count }
}
@id("app.main") fn main() -> i64 { 0 }
"""
            _, report = run(signed, (0,))
            self.assertEqual(report["status"], "proved")
            self.assertEqual(
                next(row for row in report["functions"] if row["id"] == "r.classify")[
                    "status"
                ],
                "proved",
            )
            _, verdict = run(signed, (0,), "--verdict")
            self.assertEqual(verdict["scope"], report["scope"])
            self.assertEqual(verdict["items"][0]["unproved"], [])
            run(signed, (2,), "--max-bytes", "32")
            run(signed, (2,), "--variant-induction")
            empty = signed.replace(
                "    ensures result >= 0", "    requires false\n    ensures result >= 0"
            )
            _, report = run(empty, (4,))
            self.assertEqual(report["status"], "incomplete")
            multiply = signed.replace(
                "if item.count < 0 { 0 } else { item.count }", "item.count * item.count"
            )
            _, report = run(multiply, (3,))
            self.assertEqual(report["status"], "refuted")
            self.assertEqual(
                report["functions"][0]["witness"]["replay"]["status"]["domain_id"],
                "semaprax.arithmetic.v1",
            )
            bounded = multiply.replace(
                "    ensures result >= 0",
                "    requires item.count >= -100 && item.count <= 100\n    ensures result >= 0",
            )
            self.assertEqual(run(bounded, (0,))[1]["status"], "proved")
            false = bounded.replace("ensures result >= 0", "ensures result > 0")
            _, contradicted = run(false, (3,))
            self.assertEqual(
                contradicted["functions"][0]["witness"]["replay"]["status"][
                    "domain_id"
                ],
                "semaprax.contract.v1",
            )
            for body in (
                "if item.count != 9223372036854775807 && item.count + 1 > 0 { 0 } else { 0 }",
                "if item.count == 9223372036854775807 { 0 } else { item.count + 1 }",
                "if item.count == 9223372036854775807 || item.count + 1 > 0 { 0 } else { 0 }",
            ):
                safe = signed.replace(
                    "    ensures result >= 0",
                    "    requires item.count == 9223372036854775807\n    ensures result >= 0",
                ).replace("if item.count < 0 { 0 } else { item.count }", body)
                self.assertEqual(run(safe, (0,))[1]["status"], "proved")
            for bound, expression in (
                ("9223372036854775807", "item.count + 1"),
                ("-9223372036854775808", "item.count - 1"),
            ):
                bad = signed.replace(
                    "    ensures result >= 0",
                    f"    requires item.count == {bound}\n    ensures result >= 0",
                ).replace("if item.count < 0 { 0 } else { item.count }", expression)
                _, failure = run(bad, (3,))
                self.assertEqual(failure["status"], "refuted")
                self.assertEqual(
                    failure["functions"][0]["witness"]["replay"]["status"]["domain_id"],
                    "semaprax.arithmetic.v1",
                )
            for phase, condition in (
                ("requires", "requires item.count + 1 > 0\n    ensures result >= 0"),
                ("ensures", "ensures result + 1 > 0"),
            ):
                _, failure = run(signed.replace("ensures result >= 0", condition), (3,))
                replay = failure["functions"][0]["witness"]["replay"]
                self.assertEqual(
                    (replay["phase"], replay["status"]["code"]), (phase, 1)
                )
            division = signed.replace(
                "if item.count < 0 { 0 } else { item.count }", "item.count / 2"
            )
            _, report = run(division, (2, 4))
            if report is not None:
                self.assertEqual(report["status"], "incomplete")


if __name__ == "__main__":
    unittest.main()
