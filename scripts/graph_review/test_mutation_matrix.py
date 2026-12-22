import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import mutation_matrix as matrix
from test_mutation_args import fixture

SPX = os.getenv("SPX")
TMP = os.getenv("TMPDIR")


class Selection(unittest.TestCase):
    def test_exact_cover_ties_and_unobserved(self):
        def row(**cells):
            return {
                "candidates": {key: {"status": value} for key, value in cells.items()}
            }

        rows = [
            row(a="postcondition_failed", b="returned", c="unattempted"),
            row(a="returned", b="postcondition_failed", c="unattempted"),
            row(a="postcondition_failed", b="postcondition_failed", c="unattempted"),
            row(a="postcondition_failed", b="postcondition_failed", c="unattempted"),
        ]
        self.assertEqual(
            matrix.select(rows), {"vectors": [2], "observed_killed": ["a", "b"]}
        )
        self.assertEqual(
            matrix.select([row(a="unattempted")]),
            {"vectors": [], "observed_killed": []},
        )

    def test_replay_and_compact_refusal(self):
        result = dict(
            scope="observed finite input pool",
            candidates=[],
            selection={"vectors": [], "observed_killed": []},
            executions=0,
            budget=0,
        )
        raw = matrix.render(result, False, matrix.review.MAX_REPORT)
        doc = json.loads(matrix.render(result, True, matrix.review.MAX_REPORT, raw))
        self.assertEqual(doc["receipt"], matrix.review.digest(raw))
        with self.assertRaises(ValueError):
            matrix.render(result, True, matrix.review.MAX_REPORT, b"stale")
        with self.assertRaises(ValueError):
            matrix.render(result, True, 1, raw)


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and TMP and Path(TMP).is_absolute(),
    "requires absolute SPX and TMPDIR",
)
class Live(unittest.TestCase):
    def test_matrix_attribution_budget_and_stale(self):
        with tempfile.TemporaryDirectory(dir=TMP) as d:
            work = Path(d)
            baseline, candidate, invalid, vectors = [
                work / name
                for name in ("base.spx", "mutant.spx", "invalid.spx", "vectors.json")
            ]
            original = fixture("result >= 0")
            baseline.write_bytes(original)
            candidate.write_bytes(fixture("result >= 0", "x + 1"))
            invalid.write_bytes(original)
            vectors.write_bytes(b'[["2","false"],["2","true"]]\n')
            args = (
                Path(SPX),
                baseline,
                vectors,
                "demo.root",
                "demo.helper",
                [("changed", candidate), ("invalid", invalid)],
                work,
            )
            result = matrix.run(*args)
            self.assertEqual(
                [r["status"] for r in result["candidates"]], ["killed", "invalid"]
            )
            self.assertEqual(result["selection"]["vectors"], [1])
            self.assertEqual(
                result["matrix"][1]["candidates"]["changed"]["attribution"]["location"],
                "root",
            )
            self.assertEqual(
                result["matrix"][0]["candidates"]["changed"]["status"], "returned"
            )
            self.assertEqual(baseline.read_bytes(), original)
            limited = matrix.run(*args, budget=1)
            self.assertEqual(
                limited["matrix"][0]["candidates"]["changed"]["status"], "unattempted"
            )
            self.assertEqual(limited["selection"]["vectors"], [])
            receipt = work / "receipt.json"
            receipt.write_bytes(matrix.review.encode(result) + b" ")
            proc = subprocess.run(
                [
                    sys.executable,
                    "-I",
                    "-B",
                    str(Path(matrix.__file__)),
                    "--compiler",
                    SPX,
                    "--baseline",
                    str(baseline),
                    "--vectors",
                    str(vectors),
                    "--root",
                    "demo.root",
                    "--target",
                    "demo.helper",
                    "--candidate",
                    f"changed={candidate}",
                    "--candidate",
                    f"invalid={invalid}",
                    "--scratch",
                    str(work),
                    "--verify",
                    str(receipt),
                ],
                capture_output=True,
            )
            self.assertEqual(proc.returncode, 2)
            self.assertEqual(proc.stdout, b"")
            receipt.write_bytes(matrix.review.encode(result))
            replay = subprocess.run(
                [*proc.args, "--compact"], capture_output=True, timeout=90
            )
            self.assertEqual(replay.returncode, 4, replay.stderr)
            self.assertEqual(
                replay.stdout, matrix.render(result, True, matrix.review.MAX_REPORT)
            )
            vectors.write_bytes(b'[["02","true"]]\n')
            with self.assertRaises(ValueError):
                matrix.run(*args)

    def test_callee_attribution(self):
        with tempfile.TemporaryDirectory(dir=TMP) as d:
            work = Path(d)
            baseline, candidate, vectors = [
                work / name for name in ("base.spx", "mutant.spx", "vectors.json")
            ]
            baseline.write_bytes(fixture("result == x"))
            candidate.write_bytes(fixture("result == x", "x + 1"))
            vectors.write_bytes(b'[["2","true"]]\n')
            result = matrix.run(
                Path(SPX),
                baseline,
                vectors,
                "demo.root",
                "demo.helper",
                [("changed", candidate)],
                work,
            )
            self.assertEqual(
                result["matrix"][0]["candidates"]["changed"]["attribution"]["location"],
                "callee",
            )

    def test_two_vectors_kill_distinct_mutants_and_leave_survivor(self):
        def program(first=0, second=0, third=0):
            body = (
                f"if x == 0 {{ x + {first} }} else "
                f"{{ if x == 1 {{ x + {second} }} else {{ x + {third} }} }}"
            )
            return fixture("result >= 0", body)

        with tempfile.TemporaryDirectory(dir=TMP) as d:
            work = Path(d)
            baseline = work / "base.spx"
            vectors = work / "vectors.json"
            baseline.write_bytes(program())
            vectors.write_bytes(b'[["0","true"],["1","true"]]\n')
            candidates = []
            for name, program_bytes in [
                ("first", program(first=1)),
                ("second", program(second=1)),
                ("survivor", program(third=1)),
            ]:
                path = work / (name + ".spx")
                path.write_bytes(program_bytes)
                candidates.append((name, path))
            missing = work / "missing.spx"
            missing.write_bytes(
                b'module demo;\n@id("demo.main") fn main() -> i64 { 0 }\n'
            )
            candidates.append(("missing", missing))
            result = matrix.run(
                Path(SPX),
                baseline,
                vectors,
                "demo.root",
                "demo.helper",
                candidates,
                work,
            )
            dispositions = {r["name"]: r["status"] for r in result["candidates"]}
            self.assertEqual(
                dispositions,
                {
                    "first": "killed",
                    "missing": "invalid",
                    "second": "killed",
                    "survivor": "not_killed",
                },
            )
            self.assertEqual(result["selection"]["vectors"], [0, 1])
            self.assertEqual(
                result["selection"]["arguments"], [["0", "true"], ["1", "true"]]
            )
            self.assertEqual(
                result["selection"]["observed_killed"], ["first", "second"]
            )
            for index, killed, other in [
                (0, "first", "second"),
                (1, "second", "first"),
            ]:
                cells = result["matrix"][index]["candidates"]
                self.assertEqual(cells[killed]["status"], "postcondition_failed")
                self.assertEqual(cells[killed]["attribution"]["location"], "root")
                self.assertEqual(cells[other]["status"], "returned")
                self.assertEqual(cells["survivor"]["status"], "returned")
            self.assertEqual(baseline.read_bytes(), program())
