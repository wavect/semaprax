import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import lint_delta as d  # noqa: E402


def doc(functions, findings, complete=True):
    return {
        "schema": "semaprax.lint-review.v1",
        "authority": "none",
        "functions": [
            {"id": f, "persistent": True, "skipped": None} for f in functions
        ],
        "findings": [
            dict(function=f, code=c, subject=s, start=n, end=n + 1)
            for f, c, s, n in findings
        ],
        "complete": complete,
    }


class Comparison(unittest.TestCase):
    def test_duplicates_shift_and_dropped_functions(self):
        a = doc(
            ["a", "b"],
            [
                ("a", "SPX-LINT009", "ensures", 1),
                ("a", "SPX-LINT009", "ensures", 3),
                ("b", "SPX-LINT007", "contract", 9),
            ],
        )
        b = doc(["a"], [("a", "SPX-LINT009", "ensures", 20)])
        result = d.compare(a, b)
        self.assertEqual(
            result["counts"], dict(added=0, removed=1, retained=1, dropped=1)
        )
        self.assertEqual(result["removed_functions"], ["b"])
        self.assertFalse(result["passed"])

    def test_reorder_and_new_debt(self):
        a = doc(["a", "b"], [("a", "SPX-LINT004", "x", 1)])
        b = doc(["b", "a"], [("a", "SPX-LINT004", "x", 80)])
        self.assertTrue(d.compare(a, b)["passed"])
        b["findings"].append(
            dict(function="b", code="SPX-LINT007", subject="contract", start=90, end=91)
        )
        self.assertFalse(d.compare(a, b)["passed"])
        b["findings"].pop()
        b["functions"][0]["skipped"] = "unsupported"
        b["complete"] = False
        self.assertFalse(d.compare(a, b)["passed"])

    @unittest.skipUnless(
        os.environ.get("SPX") and os.environ.get("SEMAPRAX_AUDIT_SCRATCH"),
        "local compiler required",
    )
    def test_live_drift_and_replay(self):
        with tempfile.TemporaryDirectory(
            dir=os.environ["SEMAPRAX_AUDIT_SCRATCH"]
        ) as dest:
            work = Path(dest)
            before, after, receipt = (
                work / n for n in ("before.spx", "after.spx", "report.json")
            )
            source = 'module demo;\n@id("demo.f")\nfn f(x: i64) -> i64\n    ensures true\n    ensures true\n{ 0 }\n@id("app.main")\nfn main() -> i64 { 0 }\n'
            before.write_text(source)
            after.write_text("// comment\n" + source)
            args = [
                sys.executable,
                "-I",
                "-B",
                str(Path(d.__file__).resolve()),
                "--compiler",
                os.environ["SPX"],
                "--scratch",
                dest,
                "--before",
                str(before),
                "--after",
                str(after),
                "--strict",
            ]
            run = subprocess.run(args, capture_output=True, timeout=120)
            self.assertEqual(run.returncode, 0, run.stderr)
            result = json.loads(run.stdout)
            self.assertTrue(result["passed"])
            self.assertGreaterEqual(result["counts"]["retained"], 3)
            receipt.write_bytes(run.stdout)
            replay = subprocess.run(
                args + ["--verify", str(receipt), "--brief"],
                capture_output=True,
                timeout=120,
            )
            self.assertEqual(replay.returncode, 0, replay.stderr)
            self.assertEqual(
                json.loads(replay.stdout)["evidence"], d.review.digest(run.stdout)
            )
            after.write_text("// changed\n" + source)
            stale = subprocess.run(
                args + ["--verify", str(receipt)], capture_output=True, timeout=120
            )
            self.assertEqual(stale.returncode, 2)
            self.assertFalse(stale.stdout)
            after.write_text("invalid")
            invalid = subprocess.run(args, capture_output=True, timeout=120)
            self.assertEqual(invalid.returncode, 2)
            self.assertFalse(invalid.stdout)

            after.write_text("// comment\n" + source)
            for content in (run.stdout + b" ", b"x" * (d.review.MAX_REPORT + 1)):
                receipt.write_bytes(content)
                bad = subprocess.run(
                    args + ["--verify", str(receipt)], capture_output=True, timeout=120
                )
                self.assertEqual((bad.returncode, bad.stdout), (2, b""))
            test_fn, main = source.split('@id("app.main")')
            reordered = (
                'module demo;\n@id("app.main")' + main + test_fn.split("\n", 1)[1]
            )
            for label, candidate, status, expected in (
                ("reordered", reordered, 0, {"retained": 3}),
                (
                    "dropped",
                    'module demo;\n@id("app.main")' + main,
                    1,
                    {"dropped": 3, "removed": 0},
                ),
                (
                    "new subject",
                    source.replace("x:", "y:"),
                    1,
                    {"added": 1, "removed": 1},
                ),
                ("fixed", source.replace("x:", "_x:"), 0, {"removed": 1}),
                (
                    "closure",
                    source.replace(
                        "main() -> i64 { 0 }",
                        "main() -> i64 { let offset = 2; let callback = fn(value:i64)->i64 { value + offset }; callback(40) }",
                    ),
                    1,
                    {"added": 0},
                ),
            ):
                with self.subTest(case=label):
                    after.write_text(candidate)
                    proc = subprocess.run(args, capture_output=True, timeout=120)
                    self.assertEqual(proc.returncode, status, proc.stderr)
                    report = json.loads(proc.stdout)
                    self.assertEqual(report["complete"], label != "closure")
                    for key, n in expected.items():
                        self.assertEqual(report["counts"][key], n)
                    self.assertEqual(after.read_text(), candidate)

    def test_bad_inventory(self):
        for malformed in (
            doc(["a", "a"], []),
            doc(["a"], [("b", "SPX-LINT001", "z", 1)]),
            doc(["a"], [], False),
            doc(["a"], [("a", "SPX-LINT004", "x", -1)]),
        ):
            with self.assertRaises(ValueError):
                d.compare(doc([], []), malformed)
