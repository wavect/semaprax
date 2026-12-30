"""Opt-in live whole-module verification of checked affine folds."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
FIXTURE = HERE / "contracted-fold.spx"


@unittest.skipUnless(
    os.environ.get("SPX") and importlib.util.find_spec("z3"), "SPX and Z3 required"
)
class LiveFoldContracts(unittest.TestCase):
    def test_fixed_increment_module_proof_and_stale_receipt(self):
        source = (
            FIXTURE.read_text()
            .replace("count = 12000000", "count = 2")
            .replace("acc * 31 + count", "acc * 31 + 17")
            .replace("result == 2552465940", "result == 21396")
        )
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            path, receipt = root / "input.spx", root / "receipt.json"

            def run(text, *extra):
                path.write_text(text)
                return subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        HERE / "verify_contracts.py",
                        "--compiler",
                        os.environ["SPX"],
                        "--scratch",
                        root,
                        "--source",
                        path,
                        *extra,
                    ],
                    capture_output=True,
                    timeout=120,
                )

            first = run(source)
            self.assertEqual(first.returncode, 0, (first.stderr, first.stdout[-900:]))
            report = json.loads(first.stdout)
            self.assertEqual(report["status"], "proved")
            fold = next(row for row in report["functions"] if row["id"] == "folds.fold")
            self.assertEqual(fold["affine_fold"]["increment"], "17")
            receipt.write_bytes(first.stdout)
            replay = run(source, "--verify", receipt)
            self.assertEqual((replay.returncode, replay.stdout), (0, first.stdout))
            changed = source.replace("acc * 31 + 17", "acc * 31 + 18")
            stale = run(changed, "--verify", receipt)
            self.assertEqual((stale.returncode, stale.stdout), (2, b""))
            self.assertIn(b"stale receipt", stale.stderr)
            fresh = run(changed)
            self.assertEqual(fresh.returncode, 3, (fresh.stderr, fresh.stdout[-900:]))
            rows = {r["id"]: r for r in json.loads(fresh.stdout)["functions"]}
            self.assertEqual(rows["folds.fold"]["status"], "proved")
            self.assertEqual(rows["folds.main"]["status"], "refuted")
            failure = next(
                o for o in rows["folds.main"]["obligations"] if o["status"] == "refuted"
            )
            self.assertEqual(failure["replay"]["failure"]["phase"], "ensures")

    def test_affine_calls_proof_receipt_and_refusals(self):
        source = FIXTURE.read_text()
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            path = root / "input.spx"

            def run(text, code, *extra):
                path.write_text(text)
                proc = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        HERE / "verify_contracts.py",
                        "--compiler",
                        os.environ["SPX"],
                        "--scratch",
                        root,
                        "--source",
                        path,
                        *extra,
                    ],
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(
                    proc.returncode, code, (proc.stderr, proc.stdout[-900:])
                )
                if code == 2:
                    self.assertEqual(proc.stdout, b"")
                    self.assertTrue(proc.stderr)
                    return None
                self.assertEqual(proc.stderr, b"")
                return proc.stdout

            raw = run(source, 0)
            report = json.loads(raw)
            self.assertEqual(report["engine"], "affine_calls")
            self.assertEqual(report["status"], "proved")
            self.assertEqual(report["authority"], "none")
            self.assertFalse(report["runtime_limits_proved"])
            self.assertTrue(
                all(row["status"] == "proved" for row in report["functions"])
            )
            rows = {r["id"]: r for r in report["functions"]}
            self.assertEqual(rows["folds.main"]["dependencies"], ["folds.fold"])
            proof = rows["folds.fold"]["affine_fold"]
            self.assertEqual(
                (proof["scale"], proof["offset"]), ("2087100417", "4161258112")
            )
            self.assertTrue(
                {"fold_shape.py", "fold_math.py", "fold_contracts.py", "fold_replay.py"}
                <= report["tools"]["review"].keys()
            )
            receipt = root / "receipt.json"
            receipt.write_bytes(raw)
            self.assertEqual(run(source, 0, "--verify", receipt), raw)
            run(source + "\n", 2, "--verify", receipt)

            small = source.replace("count = 12000000", "count = 2").replace(
                "result == 2552465940", "result == 19344"
            )
            false = small.replace("result >= 0 && result < 4294967296", "result < 0")
            failed = json.loads(run(false, 3))
            fold = next(row for row in failed["functions"] if row["id"] == "folds.fold")
            failure = next(
                ob for ob in fold["obligations"] if ob["status"] == "refuted"
            )
            self.assertEqual(failure["replay"]["mode"], "interpreter_trace")
            self.assertEqual(failure["replay"]["failure"]["phase"], "ensures")
            self.assertEqual(failure["replay"]["status"]["code"], 2)

            # Reachable invalid call, with the original 12M steps. Requires
            # must fail before entering the loop, even with no replay fuel
            # to complete it.
            rejected = json.loads(run(source.replace("fold(1)", "fold(-1)"), 3))
            caller = next(
                row for row in rejected["functions"] if row["id"] == "folds.main"
            )
            failed_call = next(
                ob["replay"] for ob in caller["obligations"] if "replay" in ob
            )
            self.assertEqual(failed_call["failure"]["phase"], "requires")
            self.assertEqual(
                failed_call["failure"]["stack"], ["folds.main", "folds.fold"]
            )
            self.assertEqual(failed_call["status"]["code"], 1)

            # A false claim about a long loop exceeds concrete replay.
            unknown = json.loads(run(source.replace("2552465940", "0"), 4))
            caller = next(
                row for row in unknown["functions"] if row["id"] == "folds.main"
            )
            self.assertEqual(caller["obligations"][-1]["reason"], "fold replay limit")
            self.assertNotIn("replay", caller["obligations"][-1])

            for changed in (
                source.replace("seed < 4294967296", "seed <= 4294967296"),
                source.replace("seed >= 0", "seed >= -1"),
                source.replace("acc * 31", "acc * 9223372036854775807"),
                source.replace("count -= 1", "count -= 2"),
            ):
                with self.subTest(changed=changed):
                    self.assertNotEqual(changed, source)
                    report = json.loads(run(changed, 4))
                    self.assertEqual(report["status"], "incomplete")


@unittest.skipUnless(importlib.util.find_spec("z3"), "Z3 required")
class Coefficients(unittest.TestCase):
    def test_summary_product_exceeds_u64_but_steps_fit(self):
        import z3
        import fold_math
        from fold_contracts import residue

        # A non-power-of-two modulus with a high seed. Truncating the
        # summary product to 64 bits before reducing gives a wrong word.
        m = (1 << 40) - 87
        factor = (1 << 20) - 1
        proof = fold_math.prove(2, factor, m)
        seed = m - 1
        self.assertGreater(int(proof["scale"]) * seed, (1 << 64) - 1)
        expected = (((seed * factor + 1) % m) * factor) % m
        self.assertEqual(
            z3.simplify(residue(z3.BitVecVal(seed, 64), proof)).as_long(), expected
        )


if __name__ == "__main__":
    unittest.main()
