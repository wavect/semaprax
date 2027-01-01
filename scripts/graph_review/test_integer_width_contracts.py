"""Opt-in regression for checked concrete-width contract verification."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SPX = os.environ.get("SPX", "")
SOLVER = str(Path(sys.executable).absolute())
SOURCE = """module widths;
@id("widths.step") fn step(x:i32)->i32
    requires x < 2147483647i32
    ensures result > x
{ x + 1i32 }
@id("app.main") fn main()->i64 ensures result == 0 { 0 }
"""


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and local z3-solver required",
)
class IntegerWidthContracts(unittest.TestCase):
    def test_i32_checked_addition_and_stale_receipt(self):
        with tempfile.TemporaryDirectory(prefix="integer-widths-") as directory:
            root = Path(directory).resolve()
            source, receipt = root / "input.spx", root / "receipt.json"

            def run(text, expected, *extra):
                source.write_text(text)
                result = subprocess.run(
                    [
                        SPX,
                        "verify",
                        "--contracts",
                        str(source),
                        "--solver",
                        SOLVER,
                        "--scratch",
                        str(root),
                        "--full",
                        *map(str, extra),
                    ],
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(
                    result.returncode, expected, (result.stderr, result.stdout[-1000:])
                )
                return result.stdout, json.loads(
                    result.stdout
                ) if result.stdout else None

            raw, report = run(SOURCE, 0)
            self.assertEqual(report["status"], "proved")
            receipt.write_bytes(raw)
            self.assertEqual(run(SOURCE, 0, "--replay", receipt)[0], raw)
            wrong = SOURCE.replace("x + 1i32", "x - 1i32")
            _, report = run(wrong, 3)
            self.assertEqual(report["status"], "refuted")
            run(wrong, 2, "--replay", receipt)
            nested = SOURCE.replace(
                '@id("app.main")',
                '@id("widths.outer") fn outer(x:i32)->i32 ensures result > x { step(x) }\n'
                '@id("app.main")',
            )
            for candidate, name, domain, code in (
                (nested, "widths.outer", "contract", 1),
                (
                    SOURCE.replace(
                        "requires x < 2147483647i32", "requires x == 2147483647i32"
                    ),
                    "widths.step",
                    "arithmetic",
                    1,
                ),
                (
                    SOURCE.replace("x + 1i32", "1i32 / x").replace(
                        "requires x < 2147483647i32", "requires x == 0i32"
                    ),
                    "widths.step",
                    "arithmetic",
                    4,
                ),
            ):
                _, report = run(candidate, 3)
                row = next(
                    item
                    for item in report["analysis"]["functions"]
                    if item["id"] == name
                )
                failed = next(
                    item for item in row["obligations"] if item["status"] == "refuted"
                )
                status = failed["replay"]["status"]
                self.assertEqual(
                    (status["domain_id"], status["code"]),
                    (f"semaprax.{domain}.v1", code),
                )

    def test_unsigned_boundaries_and_failures(self):
        for ty, maximum in (("u8", "255u8"), ("usize", "18446744073709551615usize")):
            with (
                self.subTest(ty=ty),
                tempfile.TemporaryDirectory(prefix="integer-unsigned-") as directory,
            ):
                root = Path(directory).resolve()
                path = root / "input.spx"
                source = f"""module unsigned;
@id("unsigned.step") fn step(x:{ty})->{ty}
    requires x < {maximum}
    ensures result > x
{{ x + 1{ty} }}
@id("app.main") fn main()->i64 ensures result == 0 {{ 0 }}
"""
                for candidate, status in (
                    (source, "proved"),
                    (source.replace("x + 1" + ty, "x - 1" + ty), "refuted"),
                ):
                    path.write_text(candidate)
                    result = subprocess.run(
                        [
                            SPX,
                            "verify",
                            "--contracts",
                            str(path),
                            "--solver",
                            SOLVER,
                            "--scratch",
                            str(root),
                            "--full",
                        ],
                        capture_output=True,
                        timeout=120,
                    )
                    self.assertEqual(
                        result.returncode,
                        0 if status == "proved" else 3,
                        (result.stderr, result.stdout[-900:]),
                    )
                    self.assertEqual(json.loads(result.stdout)["status"], status)

    def test_checked_cast_and_conversion_failure(self):
        source = """module widths;
@id("widths.cast") fn cast(x:i64)->i64
    requires x >= 0
    ensures result == x
{ i64_from_usize(usize_from_i64(x)) }
@id("app.main") fn main()->i64 ensures result == 0 { 0 }
"""
        with tempfile.TemporaryDirectory(prefix="integer-casts-") as directory:
            root = Path(directory).resolve()
            path = root / "input.spx"
            for text, expected in (
                (source, 0),
                (source.replace("    requires x >= 0\n", ""), 3),
            ):
                path.write_text(text)
                result = subprocess.run(
                    [
                        SPX,
                        "verify",
                        "--contracts",
                        str(path),
                        "--solver",
                        SOLVER,
                        "--scratch",
                        str(root),
                        "--full",
                    ],
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(
                    result.returncode, expected, (result.stderr, result.stdout[-900:])
                )
                report = json.loads(result.stdout)
                self.assertEqual(
                    report["status"], "proved" if expected == 0 else "refuted"
                )
                if expected:
                    row = next(
                        row
                        for row in report.get("analysis", report)["functions"]
                        if row["id"] == "widths.cast"
                    )
                    fault = next(
                        item
                        for item in row["obligations"]
                        if item["status"] == "refuted"
                    )
                    self.assertEqual(
                        fault["replay"]["status"]["domain_id"], "semaprax.convert.v1"
                    )
                    self.assertEqual(fault["replay"]["status"]["code"], 1)


if __name__ == "__main__":
    unittest.main()
