"""Opt-in live proofs of bounded scalar quantifier ranges."""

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
SOURCE = """module m;
@id("m.pick") fn pick(x: i64) -> i64
    requires forall i in 0..3: x >= i
    ensures forall i in 0..=2: result >= i
    ensures exists i in 1..4: i < result
    ensures forall i in 0..0: i > 0
    ensures !(exists i in 0..0: i == 0)
    ensures exists i in 0..2: i == 0 || result + 1 > 0
    ensures (forall i in 0..2: i != 0 && result + 1 > 0) || result == x
{ x }
@id("m.main") fn main() -> i64 { pick(2) }
"""


@unittest.skipUnless(
    COMPILER and Path(COMPILER).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and Z3 required",
)
class LiveRangeContracts(unittest.TestCase):
    def test_literal_ranges_replay_and_refusals(self):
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
            pick = next(row for row in report["functions"] if row["id"] == "m.pick")
            self.assertEqual(pick["status"], "proved")
            receipt.write_bytes(raw)
            self.assertEqual(run(SOURCE, 0, "--verify", receipt)[0], raw)
            run(SOURCE + "\n", 2, "--verify", receipt)

            # Only x=2 satisfies the precondition and violates the stronger
            # postcondition, at the first failing iteration i=3.
            wrong = SOURCE.replace(
                "forall i in 0..=2: result >= i", "forall i in 0..=3: result >= i"
            )
            self.assertNotEqual(wrong, SOURCE)
            _, report = run(wrong, 3)
            self.assertEqual(report["status"], "refuted")
            pick = next(row for row in report["functions"] if row["id"] == "m.pick")
            replay = pick["witness"]["replay"]
            self.assertEqual(replay["phase"], "ensures")
            self.assertEqual(replay["status"]["code"], 2)
            self.assertEqual(replay["index"], 3)
            self.assertIs(type(replay["index"]), int)

            self.assertEqual(pick["witness"]["argument"], "2")
            self.assertEqual(
                replay["stack"],
                [
                    "m.pick",
                    "quantifier:ensures:m.pick#forall_2",
                    "quantifier:ensures:m.pick#forall_2_at",
                ],
            )
            overflow = SOURCE.replace("result >= i", "result + i >= result")
            _, bad = run(overflow, 3)
            replay = bad["functions"][0]["witness"]["replay"]
            self.assertEqual(replay["status"]["domain_id"], "semaprax.arithmetic.v1")
            self.assertIn(replay["index"], (1, 2))

            too_wide = SOURCE.replace(
                "forall i in 0..3: x >= i", "forall i in 0..33: x >= i"
            )
            dynamic = SOURCE.replace(
                "forall i in 0..3: x >= i", "forall i in 0..x: x >= i"
            )
            nested = SOURCE.replace("x >= i", "(exists j in 0..2: x >= i + j)")
            for source in (too_wide, dynamic, nested):
                self.assertNotEqual(source, SOURCE)
                run(source, 2)

            sys.path.insert(0, str(HERE))
            self.addCleanup(sys.path.pop, 0)
            import verify_contracts

            verify_contracts.tool_ids()
            import record_contracts as records
            import range_shape

            path.write_text(SOURCE)
            with patch.object(
                records.z3.Solver, "check", return_value=records.z3.unknown
            ):
                result = records.generate(
                    Path(COMPILER), path, verify_contracts.tool_ids
                )
            self.assertEqual(result["status"], "incomplete")
            self.assertEqual(result["functions"][0]["reason"], "solver_unknown")

            raw, _ = records.review.compile_snapshot(Path(COMPILER), SOURCE.encode())
            nodes = {node["id"]: node for node in records.review.decode(raw)["nodes"]}
            key = "quantifier:ensures:m.pick#forall_2"
            loop = nodes[key]["body"]["statements"][-1]
            increment = loop["body"]["statements"][-1]["value"]["right"]
            self.assertEqual(
                range_shape.inspect_loop(nodes, key, "ensures")[0], "checked"
            )
            increment["value"] = "2"
            with self.assertRaisesRegex(ValueError, "unsupported range helper"):
                range_shape.inspect_loop(nodes, key, "ensures")

    def test_dynamic_ranges_use_only_prior_and_lazy_bounds(self):
        source = """module dynamic;
@id("dynamic.pick") fn pick(x: i64) -> i64
    requires x >= 1 && x <= 5
    requires forall i in 0..x: i < x
    ensures forall i in x..x + 2: i >= x
{ x }
@id("app.main") fn main() -> i64 { 0 }
"""
        lazy = """module dynamic;
@id("dynamic.pick") fn pick(x: i64) -> i64
    ensures x < 0 || x > 32 || (forall i in 0..x: i < x)
{ x }
@id("app.main") fn main() -> i64 { 0 }
"""
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            path = root / "dynamic.spx"

            def run(text, code):
                path.write_text(text)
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
                return json.loads(proc.stdout)

            self.assertEqual(run(source, 0)["status"], "proved")
            self.assertEqual(run(lazy, 0)["status"], "proved")
            wrong = source.replace(
                "forall i in x..x + 2: i >= x", "forall i in x..x + 2: i == x"
            )
            failed = run(wrong, 3)
            row = next(
                row for row in failed["functions"] if row["id"] == "dynamic.pick"
            )
            replay = row["witness"]["replay"]
            self.assertEqual(replay["phase"], "ensures")
            self.assertEqual(replay["status"]["code"], 2)
            self.assertEqual(replay["index"], int(row["witness"]["argument"]) + 1)
            self.assertGreaterEqual(replay["index"], 2)
            late = source.replace(
                "    requires x >= 1 && x <= 5\n    requires forall i in 0..x: i < x",
                "    requires forall i in 0..x: i < x\n    requires x >= 1 && x <= 5",
            )
            self.assertNotEqual(late, source)
            run(late, 2)
            # Padded iterations cannot make an empty existential true, or
            # evaluate code outside the range on an otherwise safe path.
            empty = lazy.replace("0..x: i < x", "x..0: i + 1 > i").replace(
                "(forall", "!(exists"
            )
            self.assertEqual(run(empty, 0)["status"], "proved")
            fault = lazy.replace(
                "x < 0 || x > 32 || (forall i in 0..x: i < x)",
                "forall i in x..x + 1: i == x",
            )
            counterexample = run(fault, 3)["functions"][0]["witness"]
            self.assertEqual(counterexample["argument"], str(2**63 - 1))
            self.assertEqual(
                counterexample["replay"]["status"]["domain_id"],
                "semaprax.arithmetic.v1",
            )

            sys.path.insert(0, str(HERE))
            self.addCleanup(sys.path.pop, 0)
            import verify_contracts

            verify_contracts.tool_ids()
            import record_contracts as records

            path.write_text(lazy)
            with patch.object(
                records.z3.Solver, "check", return_value=records.z3.unknown
            ):
                with self.assertRaisesRegex(ValueError, "range width not proved"):
                    records.generate(Path(COMPILER), path, verify_contracts.tool_ids)


if __name__ == "__main__":
    unittest.main()
