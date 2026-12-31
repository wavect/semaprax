"""Opt-in mutual record induction with explicit rank fields."""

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
SOURCE = (HERE / "record-mutual.spx").read_text()
RANKS = (
    "--record-rank",
    "walk.left",
    "walk.remaining",
    "--record-rank",
    "walk.right",
    "walk.remaining",
)


@unittest.skipUnless(
    COMPILER and Path(COMPILER).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and Z3 required",
)
class LiveRecordMutual(unittest.TestCase):
    def test_python_mutual_proof_and_replay(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            path, receipt = root / "input.spx", root / "full.json"

            def run(source, codes, *extra, ranks=RANKS):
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
                        *ranks,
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
            rows = {row["id"]: row for row in report["functions"]}
            for id in ("walk.left", "walk.right"):
                self.assertEqual(rows[id]["status"], "proved")
                self.assertEqual(rows[id]["induction"]["fields"], ["walk.remaining"])
            receipt.write_bytes(raw)
            self.assertEqual(run(SOURCE, (0,), "--verify", receipt)[0], raw)
            run(SOURCE + "\n", (2,), "--verify", receipt)
            run(SOURCE, (2,), ranks=("--record-rank", "walk.left", "walk.remaining"))
            run(
                SOURCE,
                (2,),
                ranks=(
                    "--record-rank",
                    "walk.left",
                    "walk.missing",
                    "--record-rank",
                    "walk.right",
                    "walk.remaining",
                ),
            )
            stalled = SOURCE.replace("d.position + 1", "d.position", 1).replace(
                "remaining: d.remaining - 1", "remaining: d.remaining", 1
            )
            _, result = run(stalled, (4,))
            self.assertEqual(result["status"], "incomplete")
            reasons = {row["id"]: row["reason"] for row in result["functions"]}
            self.assertEqual(
                reasons,
                {
                    "walk.left": "rank_not_decreasing",
                    "walk.right": "unproved_recursive_group",
                },
            )
            for key, other in [
                ("walk.left", "walk.right"),
                ("walk.right", "walk.left"),
            ]:
                info = rows[key]["induction"]
                self.assertEqual(info["group"], ["walk.left", "walk.right"])
                self.assertEqual(
                    [edge["callee"] for edge in info["checked_edges"]], [other]
                )
            grid = (
                SOURCE.replace(
                    "    requires d.position <= 9223372036854775807 - d.remaining\n", ""
                )
                .replace("d.position + 1", "d.position")
                .replace(
                    "        d.flag",
                    """        if d.position > 0 {
            left(Cursor { position: d.position - 1, remaining: 2, flag: d.flag })
        } else {
            d.flag
        }""",
                )
            )

            def ranks(a, b):
                return [
                    arg
                    for key in ("walk.left", "walk.right")
                    for f in (a, b)
                    for arg in ("--record-rank", key, "walk." + f)
                ]

            order = ranks("position", "remaining")
            _, proved = run(grid, (0,), ranks=order)
            self.assertEqual(
                [r["induction"]["edges"] for r in proved["functions"]], [2, 2]
            )
            run(grid, (4,), ranks=ranks("remaining", "position"))
            run(grid, (2,), ranks=order[:-3])
            run(grid, (2,), ranks=order + order[:3])
            unreachable = SOURCE.replace(
                "        d.flag", "        false && left(d) || d.flag"
            )
            run(unreachable, (0,))
            # Left complements the flag. Right preserves it. Both calls
            # invert the argument, so using the caller's hypothesis fails.
            distinct = (
                SOURCE.replace("flag: d.flag", "flag: !d.flag")
                .replace("ensures result == d.flag", "ensures result == !d.flag", 1)
                .replace("        d.flag", "        !d.flag", 1)
            )
            run(distinct, (0,))
            unsafe = SOURCE.replace(
                "remaining: d.remaining - 1", "remaining: d.remaining", 1
            )
            _, rejected = run(unsafe, (3,))
            self.assertEqual(
                next(
                    row["witness"]["replay"]["phase"]
                    for row in rejected["functions"]
                    if "witness" in row
                ),
                "requires",
            )
            wrong = SOURCE.replace("flag: d.flag", "flag: !d.flag", 1)
            _, failed = run(wrong, (3,))
            self.assertEqual(failed["status"], "refuted")
            witness = next(
                row["witness"]
                for row in failed["functions"]
                if row["status"] == "refuted" and "witness" in row
            )
            self.assertIn("Cursor", witness["argument"])
            self.assertEqual(witness["replay"]["phase"], "ensures")
            self.assertEqual(witness["replay"]["status"]["code"], 2)

    def test_compiler_verify_accepts_repeated_record_ranks(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            path, receipt = root / "input.spx", root / "full.json"
            path.write_text(SOURCE)
            base = [
                COMPILER,
                "verify",
                "--contracts",
                str(path),
                "--solver",
                str(Path(sys.executable).absolute()),
                "--scratch",
                str(root),
                *RANKS,
            ]

            def run(code, *extra):
                proc = subprocess.run(
                    base + list(map(str, extra)), capture_output=True, timeout=120
                )
                self.assertEqual(
                    proc.returncode, code, (proc.stderr, proc.stdout[-900:])
                )
                if code == 2:
                    self.assertEqual(proc.stdout, b"")
                    return proc.stdout, None
                return proc.stdout, json.loads(proc.stdout)

            verdict_raw, verdict = run(0)
            self.assertEqual(verdict["status"], "proved")
            self.assertEqual(verdict["authority"], "none")
            full, report = run(0, "--full")
            self.assertEqual(report["status"], "proved")
            receipt.write_bytes(full)
            self.assertEqual(run(0, "--replay", receipt)[0], verdict_raw)
            path.write_text(SOURCE + "\n")
            run(2, "--replay", receipt)


if __name__ == "__main__":
    unittest.main()
