"""Opt-in live CLI checks for action contract verification."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
SOURCE = (HERE / "../../examples/request-web/tracker.spx").resolve().read_text()
COMPILER = os.environ.get("SPX_ACTION_COMPILER")


@unittest.skipUnless(
    COMPILER and Path(COMPILER).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX_ACTION_COMPILER and Z3 required",
)
class LiveActionContracts(unittest.TestCase):
    def test_action_proof_receipt_and_refusals(self):
        source = SOURCE
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            path, receipt = root / "tracker.spx", root / "full.json"

            def run(text, code, *extra, action="requests.finish"):
                path.write_text(text)
                selection = ["--action", action] if action else ["--all-actions"]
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
                        *selection,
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
                    return None
                if "--explain" in extra:
                    return proc.stdout.decode()
                if not extra and text == source:
                    receipt.write_bytes(proc.stdout)
                return json.loads(proc.stdout)

            report = run(source, 0)
            self.assertEqual(report["status"], "proved")
            self.assertEqual(report["functions"][0]["uniqueness"]["status"], "unique")
            verdict = run(
                source, 0, "--verify", receipt, "--verdict", "--max-bytes", "512"
            )
            self.assertEqual(verdict["status"], "proved")
            run(source + "\n", 2, "--verify", receipt)
            run(source, 2, "--verify", receipt, "--max-bytes", "8")
            receipt.write_bytes(
                receipt.read_bytes().replace(
                    b'"status":"proved"', b'"status":"refuted"', 1
                )
            )
            run(source, 2, "--verify", receipt)

            miswired = source.replace(
                "state: step(state, 2, input_ticket)",
                "state: step(state, 1, input_ticket)",
            )
            self.assertNotEqual(source, miswired)
            report = run(miswired, 3)
            self.assertEqual(report["status"], "refuted")
            failure = report["functions"][0]["obligations"][-1]
            self.assertEqual(failure["phase"], "ensures")
            example = failure.get("example", failure)
            self.assertEqual(example["args"], ["5", "1"])
            self.assertEqual(example["replay"]["failure"], failure["replay"]["failure"])
            large = miswired.replace(
                "fn request_action_finish(state: i64, input_ticket: i64) -> RequestChanges",
                "fn request_action_finish(state: i64, input_ticket: i64) -> RequestChanges\n    requires input_ticket > 99",
            )
            unresolved = run(large, 3)["functions"][0]["obligations"][-1]
            self.assertEqual(unresolved["status"], "refuted")
            self.assertNotIn("example", unresolved)
            explanation = run(miswired, 3, "--explain", action=None)
            self.assertIn("ensures #1", explanation)
            self.assertIn("state=5, input_ticket=1", explanation)
            self.assertIn("4 == 6", explanation)
            self.assertIn("request_action_start", explanation)
            exact = """ensures result.state == if state == i64_shl(input_ticket, 2) + 1 {
        i64_shl(input_ticket, 2) + 2
    } else {
        state
    }"""
            self.assertIn(exact, source)
            weak = source.replace(exact, "ensures result.state >= 0")
            self.assertEqual(run(weak, 3)["status"], "ambiguous")
            # Select the finish declaration, not the first action.
            start = source.index('@id("requests.finish")')
            empty = source[:start] + source[start:].replace(
                "requires valid_state(state)",
                "requires valid_state(state) && state < 0",
                1,
            )
            self.assertEqual(run(empty, 4)["status"], "incomplete")
            extra = source.replace(
                "record RequestChanges {\n    state: i64,",
                "record RequestChanges {\n    state: i64,\n    extra: i64,",
            )
            for event in range(3):
                extra = extra.replace(
                    f"state: step(state, {event}, input_ticket) }}",
                    f"state: step(state, {event}, input_ticket), extra: 0 }}",
                )
            extra = extra.replace("title: string,", "title: string, extra: i64,")
            # A second stored field is supported, but no guarantee fixes it.
            report = run(extra, 3, action=None)
            self.assertEqual(report["status"], "ambiguous")
            self.assertEqual(len(report["functions"]), 3)
            for row in report["functions"]:
                left, right = row["uniqueness"]["witness"]["answers"]
                self.assertEqual(left["state"], right["state"])
                self.assertNotEqual(left["extra"], right["extra"])
            too_many = extra.replace(
                "extra: i64,", ", ".join(f"extra{i}: i64" for i in range(8)) + ","
            ).replace("extra: 0", ", ".join(f"extra{i}: 0" for i in range(8)))
            run(too_many, 2, action=None)
            run(source.replace('@id("requests.start")', ""), 2, action=None)
            run(source, 2, "--action", "requests.finish")
            run(source, 2, action="requests.missing")
            run(source, 2, action="requests.step")
            run("module jobs; record Job { active: bool, }", 2, action=None)
            simple = """module jobs;
record Job { active: bool, }
record JobChanges { active: bool, }
@id("jobs.flip")
fn job_action_flip(active: bool) -> JobChanges
    ensures result.active != active
{ JobChanges { active: !active } }
"""
            self.assertEqual(run(simple, 0, action=None)["status"], "proved")
            missing = simple.replace("    ensures result.active != active", "")
            self.assertIn(
                "Add an ensures clause", run(missing, 4, "--explain", action=None)
            )


if __name__ == "__main__":
    unittest.main()
