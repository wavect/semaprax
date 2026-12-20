"""Checked coverage, stable shape changes and atomic summary truncation."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import module_shape as shape
import review
from test_review import function, graph

SPX = os.getenv("SPX")
VERA = Path(__file__).resolve().parents[2] / "benchmarks/cross-language-v1/vera"


def snapshot(*nodes, metadata=False):
    data = graph(*nodes)
    if metadata:
        data["nodes"].append(dict(kind="type", id="new"))
    return shape.summarize(review.encode(data), b"source", "compiler", "root")


class Structure(unittest.TestCase):
    def test_all_components(self):
        main = function("root", "root")
        one = function("one", "two")
        two = dict(function("two", "one"), effects=["FS"])
        source = snapshot(main, one, two)
        reordered = snapshot(two, main, one)
        self.assertNotEqual(source["graph"], reordered["graph"])
        self.assertEqual(source, dict(reordered, graph=source["graph"]))
        self.assertEqual(
            source["histogram"],
            {
                "reachable": 1,
                "disconnected": 2,
                "self-recursive": 1,
                "mutual-recursive": 2,
                "effectful": 1,
                "no-effects": 2,
                "calls-local": 3,
                "missing-contract": 3,
            },
        )
        self.assertFalse(source["functions"]["one"]["reachable"])
        self.assertEqual(source["functions"]["two"]["effects"], ["FS"])

    def test_equal_totals_do_not_hide_swaps(self):
        main = function("root")
        a, b = function("a"), function("b")
        old = snapshot(main, a, dict(b, effects=["FS"]))
        new = snapshot(main, dict(a, effects=["FS"]), b, metadata=True)
        self.assertEqual(old["histogram"], new["histogram"])
        doc = shape.assemble("root", "compiler", {}, new, old)
        self.assertEqual(doc["changes"], [["a", "changed"], ["b", "changed"]])
        self.assertTrue(doc["metadata_changed"])
        summary = json.loads(shape.render(doc, 1024))
        self.assertEqual(summary["changes"], {"changed": 2})
        self.assertEqual(summary["omitted"] + len(summary["rows"]), 2)
        delta = shape.assemble(
            "root", "compiler", {}, snapshot(main, b), snapshot(main, a)
        )
        self.assertEqual(delta["changes"], [["a", "removed"], ["b", "added"]])

    def test_whole_utf8_rows_and_full_replay(self):
        snap = snapshot(function("root"), *(function(f"α{i}🦦") for i in range(13)))
        doc = shape.assemble("root", "compiler", {}, snap)
        raw = shape.render(doc)
        brief = shape.render(doc, review.MAX_REPORT, raw)
        all_rows = json.loads(brief)["rows"]
        self.assertEqual(len(all_rows), 14)
        self.assertEqual(json.loads(shape.render(doc, len(brief) - 1))["omitted"], 1)
        for limit in range(520, len(brief), 117):
            wire = shape.render(doc, limit, raw)
            self.assertLessEqual(len(wire), limit)
            item = json.loads(wire)
            self.assertEqual(item["full"], review.digest(raw))
            self.assertEqual(item["rows"], all_rows[: 14 - item["omitted"]])
            self.assertEqual(item["current"]["histogram"], snap["histogram"])
        for limit in (True, 0, 50, review.MAX_REPORT + 1):
            with self.assertRaises(ValueError):
                shape.render(doc, limit)
        with self.assertRaisesRegex(ValueError, "stale"):
            shape.render(doc, 1024, raw + b" ")

    def test_incomplete_or_unbound_inventory(self):
        for other in (
            function("other", "missing"),
            function("root"),
            dict(function("other"), persistent=False),
            dict(kind="function_template", id="other"),
        ):
            with self.assertRaises(ValueError):
                snapshot(function("root"), other)

    def test_source_drift(self):
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "input.spx"
            path.write_bytes(b"old")

            def drift(compiler, data, identity):
                path.write_bytes(b"new")
                return review.encode(graph(function("root"))), identity

            with patch.object(review, "compile_snapshot", side_effect=drift):
                with self.assertRaisesRegex(ValueError, "drift"):
                    shape.generate(Path(sys.executable), path, "root")


@unittest.skipUnless(SPX, "set SPX")
class LiveShape(unittest.TestCase):
    def test_recursion_and_explicit_replay(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch).resolve()
            source = VERA / "recursion/mutual.spx"
            cmd = [
                sys.executable,
                "-I",
                "-B",
                shape.__file__,
                "--scratch",
                root,
                "--compiler",
                SPX,
                "--root",
                "app.main",
                "--source",
                source,
            ]
            full = subprocess.run(cmd, capture_output=True, timeout=60)
            self.assertEqual(full.returncode, 0, full.stderr)
            doc = json.loads(full.stdout)
            self.assertGreaterEqual(doc["current"]["histogram"]["mutual-recursive"], 2)
            receipt = root / "receipt"
            receipt.write_bytes(full.stdout)
            args = cmd + ["--verify", receipt, "--max-bytes", "512"]
            short = subprocess.run(args, capture_output=True, timeout=60)
            self.assertEqual(short.returncode, 0, short.stderr)
            self.assertEqual(
                json.loads(short.stdout)["full"], review.digest(full.stdout)
            )
            receipt.write_bytes(full.stdout + b" ")
            failed = subprocess.run(args, capture_output=True, timeout=60)
            self.assertEqual((failed.returncode, failed.stdout), (2, b""))
            self.assertIn(b"stale", failed.stderr)


if __name__ == "__main__":
    unittest.main()
