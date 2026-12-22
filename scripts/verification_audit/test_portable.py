"""Focused tests for portable suite selection and verdicts."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
SCRIPT = HERE / "portable.py"


class Portable(unittest.TestCase):
    def test_bad_arguments_are_refused(self):
        proc = subprocess.run(
            [sys.executable, "-I", "-B", str(SCRIPT)], capture_output=True
        )
        self.assertEqual(proc.returncode, 2)
        self.assertFalse(proc.stdout)

    @unittest.skipUnless(
        all(
            os.environ.get(k)
            for k in ("SPX", "CLANG", "NODE", "SEMAPRAX_AUDIT_SCRATCH")
        ),
        "local tools not supplied",
    )
    def test_live_selection_replay_and_refusals(self):
        with tempfile.TemporaryDirectory(
            dir=os.environ["SEMAPRAX_AUDIT_SCRATCH"]
        ) as directory:
            work = Path(directory)
            source = work / "tests.spx"
            source.write_text(
                'module portable;\n@id("portable.pass")\nfn test_pass() -> i64 { 0 }\n@id("portable.fail")\nfn test_fail() -> i64 { 3 }\n'
            )
            args = [
                sys.executable,
                "-I",
                "-B",
                str(SCRIPT),
                "--compiler",
                os.environ["SPX"],
                "--source",
                str(source),
                "--scratch",
                str(work),
                "--clang",
                os.environ["CLANG"],
                "--node",
                os.environ["NODE"],
            ]
            listing = subprocess.run(args + ["--list"], capture_output=True)
            self.assertEqual(listing.returncode, 0, listing.stderr)
            self.assertEqual(
                json.loads(listing.stdout)["available"],
                ["portable.fail", "portable.pass"],
            )
            passing = subprocess.run(
                args + ["--case", "portable.pass"], capture_output=True
            )
            self.assertEqual(passing.returncode, 0, passing.stderr)
            row = json.loads(passing.stdout)
            self.assertTrue(row["passed"])
            self.assertEqual(
                row["counts"], {"passed": 1, "failed": 0, "incomplete": 0, "total": 1}
            )
            for counts in row["target_counts"].values():
                self.assertEqual(counts, {"passed": 1, "failed": 0, "incomplete": 0})
            self.assertIn("runner", row["backend_tools"])
            brief = subprocess.run(
                args + ["--case", "portable.pass", "--brief"], capture_output=True
            )
            self.assertEqual(json.loads(brief.stdout)["failures"], [])
            self.assertEqual(
                set(row["cases"][0]["lanes"]), {"interpreter", "native", "wasm"}
            )
            receipt = work / "receipt.json"
            receipt.write_bytes(passing.stdout)
            replay = subprocess.run(
                args + ["--case", "portable.pass", "--verify", str(receipt)],
                capture_output=True,
            )
            self.assertEqual(replay.stdout, passing.stdout)
            self.assertEqual(replay.returncode, 0)
            failing = subprocess.run(
                args + ["--case", "portable.fail"], capture_output=True
            )
            self.assertEqual(failing.returncode, 1, failing.stderr)
            failed = json.loads(failing.stdout)
            self.assertFalse(failed["passed"])
            self.assertEqual(failed["counts"]["failed"], 1)
            failed_brief = subprocess.run(
                args + ["--case", "portable.fail", "--brief"], capture_output=True
            )
            self.assertEqual(
                json.loads(failed_brief.stdout)["failures"][0]["id"], "portable.fail"
            )
            missing_args = list(args)
            missing_args[missing_args.index("--node") + 1] = str(work / "missing-node")
            missing = subprocess.run(
                missing_args + ["--case", "portable.pass", "--strict"],
                capture_output=True,
            )
            self.assertEqual(missing.returncode, 1, missing.stderr)
            self.assertEqual(
                json.loads(missing.stdout)["target_counts"]["wasm"]["incomplete"], 1
            )
            no_node = subprocess.run(
                missing_args + ["--case", "portable.pass", "--summary"],
                capture_output=True,
            )
            self.assertEqual(no_node.returncode, 3, no_node.stderr)
            self.assertIn(b"wasm 0/0/1", no_node.stdout)
            self.assertIn(b"cases 0/0/1", no_node.stdout)
            both = ["--case", "portable.pass", "--case", "portable.fail"]
            first = subprocess.run(args + both, capture_output=True)
            self.assertEqual(first.returncode, 1, first.stderr)
            receipt.write_bytes(first.stdout)
            reverse = subprocess.run(
                args + both[2:] + both[:2] + ["--summary", "--verify", str(receipt)],
                capture_output=True,
            )
            self.assertEqual(reverse.returncode, 1, reverse.stderr)
            self.assertEqual(
                reverse.stdout,
                b"pass/fail/incomplete cases 1/1/0 interpreter 1/1/0 native 1/1/0 wasm 1/1/0\n",
            )
            receipt.write_text("{}\n")
            altered = subprocess.run(
                args + ["--case", "portable.pass", "--verify", str(receipt)],
                capture_output=True,
            )
            self.assertEqual(altered.returncode, 2)
            self.assertFalse(altered.stdout)
            for extra in (
                ["--case", "absent"],
                ["--list", "--summary"],
                ["--brief", "--summary"],
                ["--case", "portable.pass", "--case", "portable.pass"],
                ["--list", "--case", "portable.pass"],
            ):
                out = subprocess.run(args + extra, capture_output=True)
                self.assertEqual(out.returncode, 2)
                self.assertFalse(out.stdout)
            source.write_text(
                'module portable;\n@id("portable.contract")\nfn test_contract() -> i64\n    ensures result == 0\n{\n    1\n}\n'
            )
            contract = subprocess.run(
                args + ["--strict"], capture_output=True, timeout=60
            )
            self.assertEqual(contract.returncode, 1, contract.stderr)
            observation = json.loads(contract.stdout)["cases"][0]
            self.assertEqual(observation["decision"], "agreed_failure")
            self.assertEqual(
                {v["outcome"]["failure"] for v in observation["lanes"].values()},
                {"ensures"},
            )
            source.write_text(
                source.read_text() + '@id("app.main")\nfn main() -> i64 { 0 }\n'
            )
            collision = subprocess.run(
                args + ["--list"], capture_output=True, timeout=30
            )
            self.assertEqual(collision.returncode, 2)
            self.assertFalse(collision.stdout)
