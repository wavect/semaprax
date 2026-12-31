"""Opt-in binary64 contract proofs and exact interpreter witness replay."""

import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

SPX = os.environ.get("SPX", "")
PY = sys.executable
TMPDIR = os.environ.get("TMPDIR", "")


def program(requirement, guarantee, body, result="f64"):
    return f"""module proof.floats;
@id("proof.clamp") fn clamp(x: f64) -> {result}
    requires {requirement}
    ensures {guarantee}
{{ {body} }}
@id("proof.main") fn main() -> i64 ensures result == 0 {{ 0 }}
"""


@unittest.skipUnless(
    all(p and Path(p).is_absolute() for p in (SPX, PY, TMPDIR)),
    "absolute SPX, Python with Z3, and TMPDIR required",
)
class FloatContracts(unittest.TestCase):
    def test_float_proofs_and_exact_witnesses(self):
        with tempfile.TemporaryDirectory(prefix="float-contracts-", dir=TMPDIR) as tmp:
            root = Path(tmp).resolve()
            source = root / "float.spx"
            receipt = root / "receipt.json"

            def verify(text, code, *extra):
                source.write_text(text)
                out = subprocess.run(
                    [
                        SPX,
                        "verify",
                        "--contracts",
                        str(source),
                        "--solver",
                        PY,
                        "--scratch",
                        str(root),
                        *map(str, extra),
                    ],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(out.returncode, code, (out.stdout[-1000:], out.stderr))
                if code == 2:
                    self.assertEqual(out.stdout, b"")
                    return None, None
                return out.stdout, json.loads(out.stdout)

            clamp = program(
                "x == x",
                "result >= 0.0 && result <= 1.0",
                "if x < 0.0 { 0.0 } else { if x > 1.0 { 1.0 } else { x } }",
            )
            raw, good = verify(clamp, 0, "--full")
            self.assertEqual(
                (good["engine"], good["status"], good["authority"]),
                ("float_contracts", "proved", "none"),
            )
            receipt.write_bytes(raw)
            replay, _ = verify(clamp, 0, "--full", "--replay", receipt)
            self.assertEqual(replay, raw)
            verify(clamp + "\n", 2, "--replay", receipt)

            rounding = program("x == 9007199254740992.0", "result == x", "x + 1.0")
            _, rounded = verify(rounding, 0, "--full")
            self.assertEqual(rounded["status"], "proved")

            # Each precondition isolates a single binary64 class/value. Explain
            # exposes the exact argument bits, rather than a decimal rendering.
            for requirement, expected in [
                ("x == 0.0 && 1.0 / x < 0.0", "8000000000000000"),
                ("x > 0.0 && x / 2.0 == 0.0", "0000000000000001"),
                ("x != x", "nan"),
                ("x < 0.0 && x + x == x", "fff0000000000000"),
                ("x > 0.0 && x + x == x", "7ff0000000000000"),
            ]:
                case = program(requirement, "result", "false", "bool")
                _, failure = verify(case, 3, "--explain")
                self.assertEqual(failure["status"], "refuted")
                self.assertEqual(failure["engine"], "float_contracts")
                arguments = failure["failures"][0]["arguments"]
                self.assertEqual(arguments, [expected])
                self.assertTrue(
                    expected == "nan" or re.fullmatch(r"[0-9a-f]{16}", expected)
                )
            # The counterexample must reproduce the second postcondition
            # after an earlier clause has already passed.
            wrong = program(
                "x == 9007199254740992.0",
                "result == x\n    ensures result > x",
                "x + 1.0",
            )
            _, full = verify(wrong, 3, "--full")
            self.assertEqual(full["analysis"]["scope"]["rounding"], "nearest_ties_even")
            row = next(
                r for r in full["analysis"]["functions"] if r["id"] == "proof.clamp"
            )
            (item,) = row["obligations"]
            self.assertEqual(item["clause_index"], 1)
            witness = item["replay"]
            self.assertEqual(witness["mode"], "interpreter_trace")
            self.assertEqual(witness["args"], ["4340000000000000"])
            self.assertEqual(witness["status"]["domain_id"], "semaprax.contract.v1")

            empty = program("x != x && x == x", "result", "true", "bool")
            _, excluded = verify(empty, 4, "--full")
            self.assertEqual(excluded["status"], "incomplete")
            unsupported = program(
                "x == x", "result == 0.0", "f64_from_i64(i64_from_f64(x))"
            )
            _, declined = verify(unsupported, 4, "--full")
            self.assertEqual(declined["status"], "incomplete")

    def test_solver_exhaustion_and_witness_drift(self):
        sys.path.insert(0, str(Path(__file__).resolve().parent))
        self.addCleanup(sys.path.pop, 0)
        import compiler_verify
        import float_contracts
        import float_replay
        import review

        data = program("x == x", "result == x", "x * 1.0").encode()
        compiler = Path(SPX)
        raw, binary = review.compile_snapshot(compiler, data)
        with patch.object(
            float_contracts.z3.Solver, "check", return_value=float_contracts.z3.unknown
        ):
            result = compiler_verify.check(compiler, data, raw, binary, None)
        self.assertEqual(
            (result["status"], result["reason"]), ("incomplete", "solver_unknown")
        )

        literal = next(
            n for n in review.decode(raw)["nodes"] if n["id"] == "proof.clamp"
        )["body"]["tail"]["right"]
        float_replay.argument(literal, "3ff0000000000000")
        with self.assertRaises(ValueError):
            float_replay.argument(literal, "3ff0000000000001")
        with self.assertRaises(ValueError):
            float_replay.argument(literal, "bff0000000000000")
        with self.assertRaises(ValueError):
            float_replay.spelling("7ff8000000000001")


if __name__ == "__main__":
    unittest.main()
