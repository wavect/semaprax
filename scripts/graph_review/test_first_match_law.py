"""Opt-in proof, wrong-search replay and three-engine check of the first match."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
EXAMPLE = ROOT / "examples/first-match"
SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")
NODE = shutil.which("node")

sys.path.insert(0, str(HERE))
import first_match_law as law  # noqa: E402

SEARCH = "first.search.find-index"
FAILS = "first.records.too-many-batches"
TOTAL = "first.records.negative"
LAST = ("src/search.spx", "index < length && !found", "index < length")
SKIP = ("src/search.spx", "let mut index = 0usize;", "let mut index = 1usize;")
SIZES = "vec_of<i64>(50, 4, 4, 0)"


def decide(x):
    """The example predicate: 100 / x > 20, which fails at zero."""
    return None if x == 0 else 1 <= x <= 4


KNOWN = {True: ("sat", 1), False: ("sat", -1), None: ("sat", 0)}


class Induction(unittest.TestCase):
    def states(self, loop):
        return {r["name"]: r["status"] for r in law.prove(loop)}

    def test_only_the_first_match_closes_the_induction(self):
        self.assertEqual(set(self.states(law.FIRST).values()), {"proved"})
        self.assertIsNone(law.find_witness(law.FIRST, decide, KNOWN))
        last = self.states(law.Loop(0, False))
        self.assertEqual(last["step"], "failed", last)
        self.assertEqual(last["short_circuit"], "failed", last)
        skipped = self.states(law.Loop(1, True))
        self.assertEqual(skipped["init"], "failed", skipped)

    def test_witnesses_separate_wrong_index_absence_and_late_call(self):
        last, skipped = law.Loop(0, False), law.Loop(1, True)
        self.assertEqual(law.find_witness(last, decide, KNOWN), [1, 1])
        self.assertEqual(law.find_witness(skipped, decide, KNOWN), [1])
        self.assertEqual(law.execute(skipped, [1], decide), {"outcome": "absent"})
        self.assertEqual(law.execute(last, [1, 0], decide), {"outcome": "failed"})
        self.assertEqual(
            law.execute(law.FIRST, [1, 0], decide), {"outcome": "found", "position": 0}
        )

    def test_solver_uncertainty_is_not_a_proof(self):
        with patch.object(law.z3.Solver, "check", return_value=law.z3.unknown):
            self.assertEqual(set(self.states(law.FIRST).values()), {"unknown"})


@unittest.skipUnless(
    all(p and Path(p).is_absolute() for p in (SPX, TMPDIR)),
    "absolute SPX and TMPDIR required",
)
class CheckedProject(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory(prefix="first-match-test-", dir=TMPDIR)
        self.addCleanup(work.cleanup)
        self.root = Path(work.name).resolve()

    def project(self, name, *edits):
        target = self.root / name
        shutil.copytree(EXAMPLE, target)
        for path, old, new in edits:
            text = (target / path).read_text("utf-8")
            self.assertEqual(text.count(old), 1, (path, old))
            (target / path).write_text(text.replace(old, new), "utf-8")
        return target

    def verify(self, project, code, *extra):
        out = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                str(HERE / "first_match_law.py"),
                str(project),
                "--search",
                SEARCH,
                "--compiler",
                SPX,
                "--scratch",
                str(self.root),
                *map(str, extra),
            ],
            cwd=self.root,
            capture_output=True,
            timeout=900,
        )
        self.assertEqual(out.returncode, code, (out.stdout[-900:], out.stderr))
        if code == 2:
            self.assertEqual(out.stdout, b"")
            return out.stderr, None
        return out.stdout, json.loads(out.stdout)

    def test_imported_search_and_receipt(self):
        raw, report = self.verify(self.project("good"), 0)
        self.assertEqual(report["loop"], law.FIRST._asdict())
        rows = {r["predicate"]: r for r in report["predicates"]}
        self.assertEqual(set(rows), {FAILS, TOTAL})
        self.assertEqual(rows[TOTAL]["totality"], "total")
        self.assertEqual(rows[FAILS]["totality"], "can_fail")
        self.assertEqual(rows[FAILS]["fault_input"], 0)
        self.assertIn("first.app.main", {s["caller"] for s in rows[FAILS]["sites"]})
        seen = {tuple(s["input"]): s["observed"] for s in rows[FAILS]["samples"]}
        self.assertEqual(seen[(-1, 1, 1)], {"outcome": "found", "position": 1})
        self.assertEqual(seen[(1, 0)], {"outcome": "found", "position": 0})
        self.assertEqual(seen[(-1, -1)], {"outcome": "absent"})
        self.assertEqual(seen[(0,)], {"outcome": "failed"})

        receipt = self.root / "receipt.json"
        receipt.write_bytes(raw)
        again, _ = self.verify(self.root / "good", 0, "--replay", receipt)
        self.assertEqual(again, raw)
        for name, edit in (
            ("predicate", ("src/records.spx", "100 / size > 20", "100 / size > 30")),
            ("site", ("src/app.spx", SIZES, "vec_of<i64>(50, 4, 5, 0)")),
        ):
            with self.subTest(changed=name):
                error, _ = self.verify(self.project(name, edit), 2, "--replay", receipt)
                self.assertIn(b"stale receipt", error)

    def test_wrong_searches_have_replayed_witnesses(self):
        for name, edit, reason, values, observed in (
            ("last", LAST, "not_first", [1, 1], {"outcome": "found", "position": 1}),
            ("skip", SKIP, "false_absence", [1], {"outcome": "absent"}),
        ):
            with self.subTest(name=name):
                _, report = self.verify(self.project(name, edit), 3)
                rows = {r["predicate"]: r for r in report["predicates"]}
                self.assertEqual(rows[FAILS]["reason"], reason)
                witness = rows[FAILS]["witness"]
                self.assertEqual(witness["input"], values)
                self.assertEqual(witness["observed"], observed)
                self.assertEqual(
                    witness["expected"], {"outcome": "found", "position": 0}
                )

    def test_other_loops_are_not_guessed(self):
        for name, old, new in (
            ("bound", "index < length && !found", "index <= length && !found"),
            ("result", "Some { value: at }", "Some { value: index }"),
        ):
            with self.subTest(name=name):
                project = self.project(name, ("src/search.spx", old, new))
                _, report = self.verify(project, 4)
                self.assertEqual(report["reason"], "unsupported search loop")

    @unittest.skipUnless(NODE, "node required for Core Wasm")
    def test_interpreter_native_and_core_wasm_agree(self):
        def run(*command):
            out = subprocess.run(
                [str(c) for c in command],
                cwd=self.root,
                capture_output=True,
                timeout=300,
            )
            self.assertEqual(out.returncode, 0, (out.stdout[-900:], out.stderr))
            return out.stdout.decode().strip()

        def sizes(items):
            return ("src/app.spx", SIZES, f"vec_of<i64>({items})")

        for name, edits, expected in (
            ("good", (), "1140"),
            ("last", (LAST, sizes("50, 4, 4, 50")), "1240"),
            ("skip", (SKIP, sizes("4, 50, 50, 50")), "940"),
        ):
            with self.subTest(name=name):
                project = self.project(name, *edits)
                self.assertEqual(run(SPX, "run", project), expected)
                binary, web = self.root / f"{name}-native", self.root / f"{name}-web"
                run(SPX, "build", project, "--target", "native", "-o", binary)
                self.assertEqual(run(binary), expected)
                run(SPX, "build", project, "--target", "web", "-o", web)
                runner = ROOT / "scripts/verify-web.mjs"
                self.assertEqual(run(NODE, runner, web, expected), expected)


if __name__ == "__main__":
    unittest.main()
