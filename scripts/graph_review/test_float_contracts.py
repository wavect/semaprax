"""Opt-in binary32 and binary64 contract proofs and exact interpreter witness replay."""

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


def program(requirement, guarantee, body, result="f64", param="f64"):
    return f"""module proof.floats;
@id("proof.clamp") fn clamp(x: {param}) -> {result}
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
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="float-check-", dir=TMPDIR)
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()

    def verify(self, text, code, *extra):
        root = self.root
        source = root / "float.spx"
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

    def test_float_proofs_and_exact_witnesses(self):
        receipt = self.root / "receipt.json"
        verify = self.verify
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
        row = next(r for r in full["analysis"]["functions"] if r["id"] == "proof.clamp")
        (item,) = row["obligations"]
        self.assertEqual(item["clause_index"], 1)
        witness = item["replay"]
        self.assertEqual(witness["mode"], "interpreter_trace")
        self.assertEqual(witness["args"], ["4340000000000000"])
        self.assertEqual(witness["status"]["domain_id"], "semaprax.contract.v1")

        empty = program("x != x && x == x", "result", "true", "bool")
        _, excluded = verify(empty, 4, "--full")
        self.assertEqual(excluded["status"], "incomplete")
        # The formerly unsupported conversion must produce a checked counterexample.
        converted = program("x == x", "result == 0.0", "f64_from_i64(i64_from_f64(x))")
        _, failed = verify(converted, 3, "--explain")
        self.assertEqual(failed["status"], "refuted")
        unsupported = program(
            "x == x", "result == 0.0", "f64_from_i64(i64_from_f64(x) + 1)"
        )
        _, declined = verify(unsupported, 4, "--full")
        self.assertEqual(declined["status"], "incomplete")

    def test_checked_conversions(self):
        def roundtrip(condition):
            return program(
                condition, "result == x", "i64_from_f64(f64_from_i64(x))", "i64", "i64"
            )

        def failure(source, phase, arg, code):
            _, report = self.verify(source, 3, "--explain")
            (row,) = report["failures"]
            self.assertEqual(row["phase"], phase)
            self.assertEqual(row["arguments"], [arg])
            self.assertEqual(row["clause"] is None, phase == "body")
            self.assertEqual(
                row["status"]["domain_id"],
                "semaprax.convert.v1" if code else "semaprax.contract.v1",
            )
            self.assertEqual(row["status"]["code"], code or 2)

        self.verify(
            roundtrip("x == -9223372036854775808 || x == 9007199254740992"), 0, "--full"
        )
        failure(roundtrip("x == 9007199254740993"), "ensures", "9007199254740993", None)
        failure(roundtrip("x == 9223372036854775807"), "body", "9223372036854775807", 1)
        cast = "i64_from_f64(x)"
        failure(program("x != x", "result == 0", cast, "i64"), "body", "nan", 2)
        failure(
            program("x > 0.0 && x + x == x", cast + " == 0", "true", "bool"),
            "ensures",
            "7ff0000000000000",
            1,
        )
        # Evaluation order chooses the first conversion before the NaN on the right.
        failure(
            program(
                "x == 9223372036854775808.0\n    requires "
                + cast
                + " == i64_from_f64(0.0 / 0.0)",
                "result",
                "true",
                "bool",
            ),
            "requires",
            "43e0000000000000",
            1,
        )
        self.verify(
            program(
                "x == -1.75 || x == 0.0 || x == 1.75",
                "result == f64_trunc(x)",
                "f64_from_i64(i64_from_f64(x))",
            ),
            0,
            "--full",
        )
        # NaN must never enter a conversion in an unselected arm or lazy operand.
        self.verify(
            program(
                "x != x",
                "result && (x != x || i64_from_f64(x) == 0)",
                "if x == x { i64_from_f64(x) == 0 } else { true }",
                "bool",
            ),
            0,
            "--full",
        )

    def test_binary32_and_exact_f64_functions(self):
        def single32(requirement, guarantee, body, result="bool"):
            return program(requirement, guarantee, body, result, "f32")

        def verify(text, code, projection="--full"):
            return self.verify(text, code, projection)[1]

        rounded = single32(
            "x == 16777216.0f32", "result == 0.0f32", "(x + 1.0f32) - x", "f32"
        )
        good = verify(rounded, 0)
        self.assertEqual(
            (good["engine"], good["status"]), ("float_contracts", "proved")
        )
        self.assertEqual(good["analysis"]["scope"]["format"], "IEEE-754 binary32")

        mixed = rounded.replace("x: f32", "x: f32, y: f64").replace(
            "requires x", "requires y == y && x"
        )
        self.assertEqual(verify(mixed, 4)["status"], "incomplete")
        # A negative square root produces NaN and cannot equal itself.
        bad_sqrt = program("x == -1.0", "result == result", "f64_sqrt(x)")
        self.assertEqual(
            verify(bad_sqrt, 3, "--explain")["failures"][0]["arguments"],
            ["bff0000000000000"],
        )

        for requirement, bits in [
            ("x == 0.0f32 && 1.0f32 / x < 0.0f32", "80000000"),
            ("x > 0.0f32 && x / 2.0f32 == 0.0f32", "00000001"),
            ("x != x", "nan"),
            ("x < 0.0f32 && x + x == x", "ff800000"),
            ("x > 0.0f32 && x + x == x", "7f800000"),
        ]:
            failure = verify(single32(requirement, "result", "false"), 3, "--explain")
            self.assertEqual(failure["status"], "refuted")
            self.assertEqual(failure["failures"][0]["arguments"], [bits])
            self.assertTrue(bits == "nan" or re.fullmatch(r"[0-9a-f]{8}", bits))

        functions = program(
            "x == -4.0",
            "result",
            "f64_sqrt(4.0) == 2.0 && f64_floor(-1.5) == -2.0"
            " && f64_ceil(-1.5) == -1.0 && f64_abs(x) == 4.0"
            " && f64_trunc(-1.5) == -1.0"
            " && f64_sqrt(x) != f64_sqrt(x)",
            "bool",
        )
        self.assertEqual(verify(functions, 0)["status"], "proved")

        sys.path.insert(0, str(Path(__file__).resolve().parent))
        self.addCleanup(sys.path.pop, 0)
        import float_replay
        import review

        raw, _ = review.compile_snapshot(Path(SPX), rounded.encode())
        literal = next(
            n for n in review.decode(raw)["nodes"] if n["id"] == "proof.clamp"
        )["body"]["tail"]["left"]["right"]
        float_replay.argument(literal, "3f800000", width=32)
        with self.assertRaises(ValueError):
            float_replay.argument(literal, "3f800001", width=32)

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
