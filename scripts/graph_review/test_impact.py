"""Paired impact, roots, bounds, and fresh-compiler replay."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import impact
import review
from test_review import function, graph

SPX = os.getenv("SPX")
HERE = Path(__file__).resolve().parent


def calculate(old, new, roots):
    return json.loads(
        impact.compare(
            review.encode(old),
            b"old",
            review.encode(new),
            b"new",
            "sha256:compiler",
            review.encode(roots),
        )
    )


class Impact(unittest.TestCase):
    def test_removed_edge_diamond_cycle_and_disconnected(self):
        old = graph(
            function("a", "b", "c"),
            function("b", "d"),
            function("c", "d"),
            function("d", "e"),
            function("e", "d"),
            function("other"),
        )
        new = graph(
            function("a", "b", "c"),
            function("b"),
            function("c"),
            dict(function("d", "e"), body=dict(function("d")["body"], value="2")),
            function("e", "d"),
            function("other"),
        )
        result = calculate(old, new, ["other", "a", "d"])
        rows = {r["id"]: r for r in result["roots"]}
        self.assertTrue(rows["a"]["selected"])
        self.assertFalse(rows["other"]["selected"])
        self.assertEqual(rows["d"]["old"]["distance"], 0)
        self.assertIsNone(rows["other"]["old"])
        # Every witness link leads toward a seed and decreases distance.
        for closure in (result["old"], result["new"]):
            for row in closure.values():
                if row["next"] is not None:
                    self.assertEqual(
                        closure[row["next"]]["distance"], row["distance"] - 1
                    )
                    self.assertEqual(closure[row["next"]]["seed"], row["seed"])

    def test_removed_and_added_roots(self):
        result = calculate(
            graph(function("old")), graph(function("new")), ["old", "new"]
        )
        self.assertEqual(result["selected"], 2)
        self.assertEqual([x["kind"] for x in result["changes"]], ["added", "removed"])
        rows = {x["id"]: x for x in result["roots"]}
        self.assertIsNone(rows["old"]["new"])
        self.assertIsNone(rows["new"]["old"])

    def test_inventory_and_incomplete_fail_closed(self):
        g = graph(function("root"))
        for roots in [["root", "root"], ["missing"], [1], [""]]:
            with self.assertRaises((ValueError, TypeError)):
                calculate(g, g, roots)
        incomplete = graph(
            function("root"), {"kind": "function_template", "id": "generic"}
        )
        with self.assertRaises(ValueError):
            calculate(g, incomplete, ["root"])
        self.assertTrue(calculate(g, g, [])["inventory_empty"])
        with self.assertRaises(ValueError):
            calculate(g, graph(function("root", "missing")), ["root"])

    def test_noncall_changes_select_all_and_compact_budget(self):
        one = graph(function("root"), {"kind": "record", "id": "rec", "name": "A"})
        two = graph(function("root"), {"kind": "record", "id": "rec", "name": "B"})
        result = calculate(one, two, ["root"])
        self.assertTrue(result["noncall_change"])
        self.assertTrue(result["roots"][0]["selected"])
        full = review.encode(result)
        compact = impact.brief(full, 4096)
        self.assertEqual(json.loads(compact)["receipt"], review.digest(full))
        for budget in (0, 1, review.MAX_REPORT + 1):
            with self.assertRaises(ValueError):
                impact.brief(full, budget)
        self.assertEqual(json.loads(impact.brief(full, len(compact) - 1))["omitted"], 1)

    def test_source_inventory_and_compiler_drift(self):
        g = review.encode(graph(function("root")))
        with tempfile.TemporaryDirectory() as work:
            work = Path(work)
            before, after, roots, compiler = [
                work / x for x in ("a", "b", "roots", "compiler")
            ]
            before.write_bytes(b"a")
            after.write_bytes(b"b")
            roots.write_bytes(review.encode(["root"]))
            compiler.write_bytes(b"compiler")
            binary = review.digest(b"compiler")

            def compile_one(_, source):
                if source == b"b":
                    roots.write_bytes(b"[]")
                return g, binary

            with patch.object(review, "compile_snapshot", compile_one):
                with self.assertRaises(ValueError):
                    impact.generate(compiler, before, after, roots)
            roots.write_bytes(review.encode(["root"]))
            with patch.object(
                review, "compile_snapshot", return_value=(g, "sha256:wrong")
            ):
                with self.assertRaises(ValueError):
                    impact.generate(compiler, before, after, roots)


@unittest.skipUnless(SPX, "set SPX for a real checked graph")
class LiveImpact(unittest.TestCase):
    def test_live_and_stale_handoff(self):
        source = b"""module demo;
@id("demo.leaf")
fn leaf(x: i64) -> i64 { x + 1 }
@id("demo.main")
fn main() -> i64 { leaf(2) }
"""
        changed = source.replace(b"x + 1", b"x + 2")
        with tempfile.TemporaryDirectory() as work:
            work = Path(work)
            before, after, roots, receipt = [
                work / x for x in ("old.spx", "new.spx", "roots.json", "receipt.json")
            ]
            before.write_bytes(source)
            after.write_bytes(changed)
            roots.write_bytes(b'["demo.main"]\n')
            command = [
                sys.executable,
                "-I",
                "-B",
                str(HERE / "impact.py"),
                "--compiler",
                SPX,
                "--before",
                str(before),
                "--after",
                str(after),
                "--roots",
                str(roots),
            ]
            result = subprocess.run(command, capture_output=True, timeout=120)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertTrue(json.loads(result.stdout)["roots"][0]["selected"])
            receipt.write_bytes(result.stdout)
            valid = subprocess.run(
                command + ["--verify", str(receipt), "--max-bytes", "4096"],
                capture_output=True,
                timeout=120,
            )
            self.assertEqual(valid.returncode, 0, valid.stderr)
            packed = subprocess.run(
                command + ["--verify", str(receipt), "--max-bytes", "4096", "--packed"],
                capture_output=True,
                timeout=120,
            )
            self.assertEqual(packed.returncode, 0, packed.stderr)
            self.assertEqual(packed.stdout, impact.packed_brief(result.stdout, 4096))
            self.assertEqual(json.loads(packed.stdout)[2], review.digest(result.stdout))
            roots.write_bytes(b'[ "demo.main" ]\n')
            stale = subprocess.run(
                command + ["--verify", str(receipt)], capture_output=True, timeout=120
            )
            self.assertEqual(stale.returncode, 1)
            self.assertEqual(stale.stdout, b"")
            stale_packed = subprocess.run(
                command + ["--verify", str(receipt), "--max-bytes", "4096", "--packed"],
                capture_output=True,
                timeout=120,
            )
            self.assertEqual(stale_packed.returncode, 1)
            self.assertEqual(stale_packed.stdout, b"")
