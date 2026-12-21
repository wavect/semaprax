import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import mutation_args

SPX = os.getenv("SPX")
TMP = os.getenv("TMPDIR")


def fixture(helper_contract, helper_body="x + 0", root_body="helper(x)"):
    return f"""module demo;
@id("demo.helper") fn helper(x: i64) -> i64
    ensures {helper_contract}
{{ {helper_body} }}
@id("demo.root") fn root(x: i64, enabled: bool) -> i64
    ensures result == x
{{ if enabled {{ {root_body} }} else {{ x }} }}
@id("demo.main") fn main() -> i64 {{ 0 }}
""".encode()


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and TMP and Path(TMP).is_absolute(),
    "requires absolute SPX and TMPDIR",
)
class Live(unittest.TestCase):
    def test_returned_and_failed_boolean_result(self):
        baseline = b"""module demo;
@id("demo.flip") fn flip(x: bool) -> bool { x }
@id("demo.root") fn root(x: bool) -> bool
    ensures result == x
{ if x { flip(x) } else { false } }
@id("demo.main") fn main() -> i64 { 0 }
"""
        with tempfile.TemporaryDirectory(dir=TMP) as directory:
            work = Path(directory)
            before, after = work / "before.spx", work / "after.spx"
            before.write_bytes(baseline)
            after.write_bytes(baseline.replace(b"{ x }", b"{ !x }"))
            for value, expected in [("false", 4), ("true", 0)]:
                wire, code = mutation_args.run(
                    Path(SPX), before, after, "demo.root", "demo.flip", [value], work
                )
                self.assertEqual(code, expected)
                row = json.loads(wire)["candidate"]
                if expected == 4:
                    self.assertNotIn("attribution", row)
                else:
                    self.assertEqual(row["attribution"]["location"], "root")

    def test_root_callee_and_negative_controls(self):
        with tempfile.TemporaryDirectory(dir=TMP) as directory:
            work = Path(directory)
            baseline, candidate = work / "base.spx", work / "candidate.spx"
            compiler = Path(SPX)
            for contract, location in [
                ("result == x", "callee"),
                ("result >= 0", "root"),
            ]:
                original = fixture(contract)
                baseline.write_bytes(original)
                candidate.write_bytes(fixture(contract, "x + 1"))
                wire, code = mutation_args.run(
                    compiler,
                    baseline,
                    candidate,
                    "demo.root",
                    "demo.helper",
                    ["2", "true"],
                    work,
                )
                self.assertEqual(code, 0)
                report = json.loads(wire)
                self.assertEqual(
                    report["candidate"]["attribution"]["location"], location
                )
                self.assertEqual(
                    report["candidate"]["attribution"]["function"],
                    "demo.helper" if location == "callee" else "demo.root",
                )
                self.assertEqual(report["baseline"]["outcome"]["kind"], "returned")
                self.assertEqual(baseline.read_bytes(), original)
                self.assertNotEqual(
                    report["candidate"]["graph"], report["candidate"]["wrapper_graph"]
                )
                if location == "root":
                    receipt = work / "receipt.json"
                    receipt.write_bytes(wire + b" ")
                    proc = subprocess.run(
                        [
                            sys.executable,
                            str(Path(mutation_args.__file__)),
                            "--compiler",
                            SPX,
                            "--baseline",
                            str(baseline),
                            "--candidate",
                            str(candidate),
                            "--root",
                            "demo.root",
                            "--target",
                            "demo.helper",
                            "--arg",
                            "2",
                            "--arg",
                            "true",
                            "--scratch",
                            str(work),
                            "--verify",
                            str(receipt),
                        ],
                        capture_output=True,
                    )
                    self.assertEqual(proc.returncode, 2)
                    self.assertEqual(proc.stdout, b"")
            for bad_args in (
                ["02", "true"],
                ["2", "True"],
                ["2"],
                ["2", "true);main()"],
            ):
                with self.subTest(bad_args=bad_args), self.assertRaises(ValueError):
                    mutation_args.run(
                        compiler,
                        baseline,
                        candidate,
                        "demo.root",
                        "demo.helper",
                        bad_args,
                        work,
                    )
            candidate.write_bytes(baseline.read_bytes())
            with self.assertRaises(ValueError):
                mutation_args.run(
                    compiler,
                    baseline,
                    candidate,
                    "demo.root",
                    "demo.helper",
                    ["2", "true"],
                    work,
                )
            # Deleting checked arithmetic also changes the cleanup inventory.
            candidate.write_bytes(fixture("result >= 0", "x"))
            with self.assertRaisesRegex(ValueError, "isolated helper-body"):
                mutation_args.run(
                    compiler,
                    baseline,
                    candidate,
                    "demo.root",
                    "demo.helper",
                    ["2", "true"],
                    work,
                )
            candidate.write_bytes(fixture("result >= 0", "x + 1", "helper(x) + 1"))
            with self.assertRaises(ValueError):
                mutation_args.run(
                    compiler,
                    baseline,
                    candidate,
                    "demo.root",
                    "demo.helper",
                    ["2", "true"],
                    work,
                )
