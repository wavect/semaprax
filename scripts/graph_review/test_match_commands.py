"""Standalone scalar match command parity with whole-module verification."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from test_scalar_matches import DIRECT, RECURSIVE

HERE = Path(__file__).resolve().parent


@unittest.skipUnless(
    os.environ.get("SPX") and importlib.util.find_spec("z3"), "SPX and Z3 required"
)
class LiveMatchCommands(unittest.TestCase):
    def test_match_commands_proof_replay_and_stale_receipt(self):
        direct = DIRECT.replace(
            "classify(2) } else", "i64_bit_and(classify(2), 255) } else"
        )
        recursive = RECURSIVE.replace(
            "down(value - 1)", "i64_bit_and(down(value - 1), 255)"
        )
        cases = (
            (
                "prove_calls.py",
                direct,
                direct.replace("0 | 1 => 7", "0 | 1 => 8"),
                "scalar.classify",
            ),
            (
                "prove_induction.py",
                recursive,
                recursive.replace("0 => 0", "0 => 1"),
                "scalar.down",
            ),
        )
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            source = root / "match.spx"

            def run(command, text, expected, *extra):
                source.write_text(text)
                proc = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        HERE / command,
                        "--compiler",
                        os.environ["SPX"],
                        "--scratch",
                        root,
                        "--source",
                        source,
                        *extra,
                    ],
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(
                    proc.returncode, expected, (proc.stderr, proc.stdout[-900:])
                )
                if expected == 2:
                    self.assertEqual(proc.stdout, b"")
                    self.assertTrue(proc.stderr)
                    return None
                self.assertEqual(proc.stderr, b"")
                return proc.stdout

            for command, good, bad, target in cases:
                with self.subTest(command=command):
                    full = run(command, good, 0)
                    standalone = json.loads(full)
                    module = json.loads(run("verify_contracts.py", good, 0))
                    self.assertEqual(standalone["status"], "proved")
                    self.assertIn("bitwise", standalone["profile"])
                    self.assertTrue(
                        {"call_eval.py", "scalar_matches.py", "variant_terms.py"}
                        <= standalone["tools"]["review"].keys()
                    )
                    self.assertEqual(standalone["functions"], module["functions"])
                    receipt = root / "receipt.json"
                    receipt.write_bytes(full)
                    self.assertEqual(run(command, good, 0, "--verify", receipt), full)
                    run(command, good + "\n", 2, "--verify", receipt)

                    standalone = json.loads(run(command, bad, 3))
                    module = json.loads(run("verify_contracts.py", bad, 3))
                    left = next(r for r in standalone["functions"] if r["id"] == target)
                    right = next(r for r in module["functions"] if r["id"] == target)

                    def slots(row):
                        return [
                            (o["phase"], o["index"], o["status"], o["reason"])
                            for o in row["obligations"]
                        ]

                    self.assertEqual(slots(left), slots(right))
                    replay = left.get("replay") or next(
                        o["replay"]
                        for o in left["obligations"]
                        if o["status"] == "refuted"
                    )
                    self.assertEqual(replay["mode"], "interpreter_trace")
                    self.assertEqual(replay["failure"]["phase"], "ensures")


if __name__ == "__main__":
    unittest.main()
