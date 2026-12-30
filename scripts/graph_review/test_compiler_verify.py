"""Opt-in end-to-end compiler contract verification and receipt replay."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
COMPILER = os.environ.get("SPX")
SOLVER = Path(sys.executable).absolute()
SOURCE = (HERE / "variant-contract.spx").read_text()


@unittest.skipUnless(
    COMPILER and Path(COMPILER).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and local z3-solver required",
)
class LiveCompilerVerify(unittest.TestCase):
    def test_contract_verdict_replay_and_refusals(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            source, receipt = root / "input.spx", root / "full.json"

            def run(text, code, *extra, solver=SOLVER, scratch=root):
                source.write_text(text)
                proc = subprocess.run(
                    [
                        COMPILER,
                        "verify",
                        "--contracts",
                        str(source),
                        "--solver",
                        str(solver),
                        "--scratch",
                        str(scratch),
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

            raw, verdict = run(SOURCE, 0)
            self.assertEqual(verdict["status"], "proved")
            self.assertEqual(verdict["authority"], "none")
            full, report = run(SOURCE, 0, "--full")
            self.assertEqual(report["status"], "proved")
            receipt.write_bytes(full)
            replay, _ = run(SOURCE, 0, "--replay", receipt)
            self.assertEqual(replay, raw)
            run(SOURCE + "\n", 2, "--replay", receipt)

            def alter_hash(value):
                if isinstance(value, dict):
                    for key, child in value.items():
                        if isinstance(child, str) and child.startswith("sha256:"):
                            value[key] = (
                                "sha256:"
                                + ("0" if child[7] != "0" else "1")
                                + child[8:]
                            )
                            return True
                        if alter_hash(child):
                            return True
                elif isinstance(value, list):
                    return any(alter_hash(item) for item in value)
                return False

            changed = json.loads(full)
            self.assertTrue(alter_hash(changed["tools"]))
            receipt.write_bytes(
                (
                    json.dumps(
                        changed,
                        sort_keys=True,
                        ensure_ascii=False,
                        separators=(",", ":"),
                    )
                    + "\n"
                ).encode()
            )
            run(SOURCE, 2, "--replay", receipt)
            wrong = SOURCE.replace("if n < 0 => n", "if n < 0 => 0")
            self.assertNotEqual(wrong, SOURCE)
            _, failure = run(wrong, 3)
            self.assertEqual(failure["status"], "refuted")
            self.assertEqual(failure["authority"], "none")
            incomplete = SOURCE.replace("    ensures result == x\n", "", 1)
            _, partial = run(incomplete, 4)
            self.assertEqual(partial["status"], "incomplete")
            run(SOURCE, 2, solver=root / "missing-solver")
            run(SOURCE, 2, scratch=root / "missing-scratch")
            if os.name == "posix" and Path("/usr/bin/true").is_file():
                run(SOURCE, 2, solver="/usr/bin/true")
            quantified = """module ranges;
@id("ranges.identity") fn identity(x: i64) -> i64
    ensures forall i in 0..3: result + i >= result
{ x }
@id("app.main") fn main() -> i64 { 0 }
""".replace(
                "    ensures forall",
                "    requires x <= 9223372036854775805\n    ensures forall",
            )
            _, range_report = run(quantified, 0)
            self.assertEqual(range_report["status"], "proved")
            self.assertEqual(range_report["authority"], "none")
            run(SOURCE, 2, "--full", "--full")
            run(SOURCE, 2, "--unknown")


if __name__ == "__main__":
    unittest.main()
