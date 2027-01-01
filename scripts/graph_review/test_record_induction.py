"""Opt-in record countdown induction and concrete failure replay."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
COMPILER = os.environ.get("SPX")
SOURCE = (HERE / "record-countdown.spx").read_text()


@unittest.skipUnless(
    COMPILER and Path(COMPILER).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and Z3 required",
)
class LiveRecordInduction(unittest.TestCase):
    def test_countdown_proof_replay_and_refusals(self):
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

            raw, report = run(SOURCE, (0,))
            self.assertEqual(report["status"], "proved")
            self.assertFalse(report["runtime_limits_proved"])
            row = next(
                row for row in report["functions"] if row["id"] == "countdown.down"
            )
            self.assertEqual(row["status"], "proved")
            self.assertEqual(
                row["induction"],
                {
                    "field": "countdown.count",
                    "edges": 1,
                    "runtime_limits_proved": False,
                },
            )
            receipt.write_bytes(raw)
            self.assertEqual(run(SOURCE, (0,), "--verify", receipt)[0], raw)
            run(SOURCE + "\n", (2,), "--verify", receipt)

            wrong = SOURCE.replace("        d.enabled\n", "        !d.enabled\n", 1)
            self.assertNotEqual(wrong, SOURCE)
            _, report = run(wrong, (3,))
            self.assertEqual(report["status"], "refuted")
            row = next(
                row for row in report["functions"] if row["id"] == "countdown.down"
            )
            replay = row["witness"]["replay"]
            self.assertEqual(replay["phase"], "ensures")
            self.assertEqual(replay["status"]["code"], 2)
            self.assertIn("Countdown", row["witness"]["argument"])

            # The postcondition fails only after returning from a smaller call.
            recursive = SOURCE.replace("enabled: d.enabled", "enabled: !d.enabled")
            _, report = run(recursive, (3,))
            fault = report["functions"][0]["witness"]
            self.assertIn("count: 1,", fault["argument"])
            self.assertEqual(fault["replay"]["phase"], "ensures")
            # A false callee precondition and an overflowing argument are
            # distinct faults, even though neither permits using the summary.
            bad_call = SOURCE.replace("d.count - 1", "d.count - 2")
            _, report = run(bad_call, (3,))
            fault = report["functions"][0]["witness"]["replay"]
            self.assertEqual(fault["phase"], "requires")
            self.assertEqual(fault["stack"], ["countdown.down"] * 2)
            overflow = SOURCE.replace("d.count - 1", "d.count + 1")
            _, report = run(overflow, (3,))
            fault = report["functions"][0]["witness"]["replay"]
            self.assertEqual(fault["status"]["domain_id"], "semaprax.arithmetic.v1")
            self.assertEqual(fault["phase"], "body")

            deep = SOURCE.replace(
                "enabled: d.enabled",
                "enabled: if d.count == 13 { !d.enabled } else { d.enabled }",
            )
            _, report = run(deep, (4,))
            self.assertEqual(report["functions"][0]["reason"], "recursive_replay_limit")
            self.assertNotIn("witness", report["functions"][0])

            # Neither a skipped nondecreasing call nor an earlier summary
            # can discharge the proof for the other branch.
            call = "down(Countdown { count: d.count - 1, enabled: d.enabled })"
            lazy = SOURCE.replace(call, "(false && down(d)) || " + call)
            _, report = run(lazy, (0,))
            self.assertEqual(report["functions"][0]["induction"]["edges"], 2)
            _, report = run(SOURCE.replace(call, call + " && down(d)"), (4,))
            self.assertEqual(report["functions"][0]["reason"], "rank_not_decreasing")
            missing = SOURCE.replace("    requires d.count >= 0\n", "")
            stalled = SOURCE.replace("count: d.count - 1", "count: d.count")
            rising = SOURCE.replace(
                "count: d.count - 1",
                "count: if d.count < 9223372036854775807 { d.count + 1 } else { d.count }",
            )
            prefix, rest = SOURCE.split('@id("countdown.down")', 1)
            body, main = rest.split('@id("app.main")', 1)
            mutual = (
                prefix
                + '@id("countdown.down")'
                + body.replace("down(Countdown", "next(Countdown")
                + '@id("countdown.next")'
                + body.replace("fn down(", "fn next(")
                + '@id("app.main")'
                + main
            )
            for changed in (missing, stalled, rising, mutual):
                with self.subTest(source=changed):
                    self.assertNotEqual(changed, SOURCE)
                    _, result = run(changed, (2, 4))
                    if result is not None:
                        self.assertEqual(result["status"], "incomplete")

    def test_unknown_and_mismatched_edge_inventory(self):
        sys.path.insert(0, str(HERE))
        self.addCleanup(sys.path.pop, 0)
        import verify_contracts

        verify_contracts.tool_ids()
        import record_contracts as records

        raw, binary = records.review.compile_snapshot(Path(COMPILER), SOURCE.encode())
        nodes = {n["id"]: n for n in records.review.decode(raw)["nodes"]}
        node = nodes["countdown.down"]
        args = Path(COMPILER), binary, SOURCE.encode(), nodes, node
        with patch.object(records.z3.Solver, "check", return_value=records.z3.unknown):
            result = records.prove(*args)
        self.assertEqual(result["status"], "incomplete")
        self.assertEqual(result["reason"], "solver_unknown")
        node["calls"] = []
        with self.assertRaisesRegex(ValueError, "unsupported recursive record"):
            records.prove(*args)


if __name__ == "__main__":
    unittest.main()
