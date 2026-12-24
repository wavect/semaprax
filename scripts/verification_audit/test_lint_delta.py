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

    def test_new_accepted_outputs(self):
        def side(*calls):
            source, rows = b"", []
            for function, call, subject, reason in calls:
                start = len(source)
                source += call.encode()
                rows.append(
                    dict(
                        function=function,
                        subject=subject,
                        reason=reason,
                        line=1,
                        start=start,
                        end=len(source),
                    )
                )
            return {"accepted": rows} if rows else {}, source

        flow = "env_value_utf8 to stdout_append"
        one = ("a", "println(x)", flow, "public")

        def added(before, after):
            (old, first), (new, second) = side(*before), side(*after)
            return len(d.new_accepted((old, new), (first, second)))

        self.assertEqual(added([], []), 0)
        self.assertEqual(added([], [one]), 1)
        self.assertEqual(added([one], []), 0)
        self.assertEqual(added([("b", "log(y)", None, "fixed"), one], [one]), 0)
        self.assertEqual(added([one], [one, one]), 1)
        # A moved acceptance keeps the count and is still a new decision.
        for changed in (
            ("b", *one[1:]),
            ("a", "println(y)", *one[2:]),
            ("a", "println(x)", None, "public"),
            (*one[:3], "other"),
        ):
            with self.subTest(changed=changed):
                self.assertEqual(added([one], [changed]), 1)
        report, source = side(one)
        for field, value in (("end", len(source) + 1), ("start", -1), ("reason", None)):
            broken = {"accepted": [report["accepted"][0] | {field: value}]}
            with self.assertRaises(ValueError):
                d.new_accepted(({}, broken), (b"", source))

    @unittest.skipUnless(
        os.environ.get("SPX") and os.environ.get("SEMAPRAX_AUDIT_SCRATCH"),
        "local compiler required",
    )
    def test_live_new_accepted_output(self):
        with tempfile.TemporaryDirectory(
            dir=os.environ["SEMAPRAX_AUDIT_SCRATCH"]
        ) as dest:
            before, after = Path(dest) / "before.spx", Path(dest) / "after.spx"
            effects = "{ process.environment.read, process.stdout.write }"
            source = (
                "module demo;\npermit " + effects + '\n@id("app.main")\n'
                "fn main() -> i64\n    uses " + effects + "\n    ensures true\n"
                "{\n    let value: str = env_value_utf8(0usize);\n    0\n}\n"
            )
            accepted = source.replace(
                "    0\n",
                '    @audit("public") stdout_write(str_as_bytes(value));\n    0\n',
            )
            for old, new, options, status in (
                (source, accepted, ["--strict"], 0),
                (source, accepted, ["--no-new-accepted"], 1),
                (source, accepted, ["--strict", "--no-new-accepted"], 1),
                (accepted, "// moved\n" + accepted, ["--no-new-accepted"], 0),
                (accepted, source, ["--strict", "--no-new-accepted"], 0),
            ):
                before.write_text(old)
                after.write_text(new)
                command = [sys.executable, "-I", "-B", str(Path(d.__file__).resolve())]
                command += ["--compiler", os.environ["SPX"], "--scratch", dest]
                command += ["--before", str(before), "--after", str(after), "--brief"]
                run = subprocess.run(
                    command + options, capture_output=True, timeout=120
                )
                self.assertEqual(run.returncode, status, run.stderr)
                brief = json.loads(run.stdout)
                added = int(old == source and new == accepted)
                self.assertEqual(brief["accepted_added"], added)

    def test_bad_inventory(self):
        for malformed in (
            doc(["a", "a"], []),
            doc(["a"], [("b", "SPX-LINT001", "z", 1)]),
            doc(["a"], [], False),
            doc(["a"], [("a", "SPX-LINT004", "x", -1)]),
        ):
            with self.assertRaises(ValueError):
                d.compare(doc([], []), malformed)
