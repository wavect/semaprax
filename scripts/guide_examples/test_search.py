"""Bounded extraction, full receipt and continuation controls."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
import search


GUIDE = b"""# Heading

```semaprax
module x;
```

<!-- expect: SPX-P220 -->

```semaprax
invalid
```
"""


class Extraction(unittest.TestCase):
    def test_supplement_drift_refuses_receipt(self):
        scratch = os.environ.get("SEMAPRAX_EDITOR_BUFFER_TMP") or os.environ.get(
            "TMPDIR"
        )
        if not scratch:
            self.skipTest("set SSD scratch directory")
        with tempfile.TemporaryDirectory(dir=scratch) as name:
            root = Path(name)
            compiler = root / "compiler"
            compiler.write_bytes(b"trusted fixture")
            (root / "sample.spx").write_bytes(b"module x;\n")
            source = root / "other.spx"
            source.write_bytes(b"module y;\n")
            calls = 0

            def fake(argv, work, limit=search.MAX_GUIDE):
                nonlocal calls
                if argv[1:4] == ["help", "language", "all"]:
                    calls += 1
                    if calls == 2:
                        source.write_bytes(b"module changed;\n")
                    return 0, GUIDE, b""
                if argv[1] == "check":
                    return (
                        0,
                        search.encode(
                            dict(
                                status="verified",
                                path="example.spx",
                                revision="sha256:" + "a" * 64,
                            )
                        ),
                        b"",
                    )
                return 0, b"", b""

            with (
                patch.object(search, "CATALOG_DIR", root),
                patch.object(
                    search,
                    "CATALOG",
                    (
                        ("unique supplemental topic", "sample.spx"),
                        ("other topic", "other.spx"),
                    ),
                ),
            ):
                with self.assertRaisesRegex(ValueError, "catalog drift"):
                    search.generate(
                        compiler,
                        "supplemental topic",
                        "positive",
                        root,
                        run=fake,
                        catalog=True,
                    )

    def test_diagnostic_needs_a_structured_error(self):
        row = {
            "severity": "error",
            "code": "SPX-P220",
            "message": "bad",
            "path": "example.spx",
            "location": None,
            "help": None,
        }
        good = search.encode(row)
        search.checked_example(1, good, b"", "SPX-P220")
        for code, out, err in [
            (1, b"bad SPX-P220\\n", b""),
            (1, good, b"SPX-P220"),
            (0, good, b""),
            (1, search.encode(dict(row, severity="warning")), b""),
            (1, good + b'{"status":"verified"}\\n', b""),
            (1, good.replace(b"{", b'{"code":"x",'), b""),
        ]:
            with self.assertRaises(ValueError):
                search.checked_example(code, out, err, "SPX-P220")

    def test_examples_are_distinct_and_exact(self):
        rows = search.extract(GUIDE)
        self.assertEqual(len(rows), 2)
        self.assertEqual(rows[0]["source"], "module x;\n")
        self.assertIsNone(rows[0]["expected"])
        self.assertEqual(rows[1]["expected"], "SPX-P220")
        self.assertEqual(rows[1]["ordinal"], 1)

    def test_bad_fences_and_markers_refused(self):
        for value in (
            b"# x\n```semaprax\nmissing\n",
            b"# x\n<!-- expect: bad -->\n```semaprax\nx\n```\n",
            b"# x\n```semaprax\n```nested\n```\n",
            b"\xff",
        ):
            with self.assertRaises((ValueError, UnicodeDecodeError)):
                search.extract(value)

    def test_pagination_bound_and_stale(self):
        doc = dict(
            schema="semaprax.guide-examples.v1",
            compiler="c",
            guide="g",
            query="x",
            mode="positive",
            rows=search.extract(GUIDE),
            total=2,
        )
        full = search.encode(doc)
        entire = search.page(full, None, 100000)
        first = json.loads(search.page(full, None, len(entire) - 1))
        self.assertEqual(len(first["rows"]), 1)
        second = json.loads(search.page(full, first["next"], 100000))
        self.assertEqual(second["offset"], 1)
        self.assertIsNone(second["next"])
        for cursor in (
            "bad",
            "sha256:" + "0" * 64 + ":1",
            search.digest(full) + ":02",
            search.digest(full) + ":3",
        ):
            with self.assertRaises(ValueError):
                search.page(full, cursor, 100000)
        with self.assertRaises(ValueError):
            search.page(full, None, 5)

    def test_empty_results_and_utf8_budget(self):
        doc = dict(
            compiler="c", guide="g", query="é", mode="positive", rows=[], total=0
        )
        full = search.encode(doc)
        p = search.page(full, None, 10000)
        self.assertEqual(json.loads(p)["total"], 0)
        with self.assertRaises(ValueError):
            search.page(full, None, len(p) - 1)


@unittest.skipUnless(os.getenv("SPX"), "set SPX for live guide checks")
class InstalledGuide(unittest.TestCase):
    def test_runnable_supplement(self):
        compiler = Path(os.environ["SPX"])
        scratch = os.environ.get("SEMAPRAX_EDITOR_BUFFER_TMP") or os.environ.get(
            "TMPDIR"
        )
        if not scratch:
            self.skipTest("set SSD scratch directory")
        with tempfile.TemporaryDirectory(dir=scratch) as name:
            folder = Path(name)
            for term, filename, expected in (
                ("Floating-point records and precision", "floating-point.spx", b"7\n"),
                ("Unsigned usize arithmetic", "usize-arithmetic.spx", b"0\n"),
                ("Iterator map filter and fold", "iterator-transform.spx", b"10\n"),
            ):
                wire = search.generate(compiler, term, "positive", folder, catalog=True)
                doc = json.loads(wire)
                self.assertEqual(len(doc["rows"]), 1)
                source = (search.CATALOG_DIR / filename).read_bytes()
                self.assertEqual(doc["rows"][0]["source"].encode(), source)
                self.assertEqual(doc["rows"][0]["source_sha256"], search.digest(source))
                self.assertEqual(
                    json.loads(search.page(wire, None, 8192))["catalog"], doc["catalog"]
                )
                (folder / "example.spx").write_bytes(source)
                self.assertEqual(
                    search.invoke([str(compiler), "run", "example.spx"], folder),
                    (0, expected, b""),
                )

    def test_recursion_and_intentional_error(self):
        compiler = Path(os.environ["SPX"])
        with tempfile.TemporaryDirectory() as name:
            folder = Path(name)
            wire = search.generate(compiler, "recursion", "positive", folder)
            rows = json.loads(wire)["rows"]
            self.assertEqual(len(rows), 1)
            self.assertIn("fn triangular(", rows[0]["source"])
            (folder / "example.spx").write_text(rows[0]["source"])
            # Execute only the known local fixture after comparing all its bytes.
            guide = (
                Path(__file__).resolve().parents[2] / "docs/AGENT-QUICK-REFERENCE.md"
            ).read_bytes()
            self.assertIn(b"```semaprax\n" + rows[0]["source"].encode() + b"```", guide)
            self.assertEqual(
                search.invoke([compiler, "run", "example.spx"], folder),
                (0, b"55\n", b""),
            )
            bad = json.loads(
                search.generate(compiler, "bad.constructor", "diagnostic", folder)
            )
            self.assertEqual([r["expected"] for r in bad["rows"]], ["SPX-P220"])
            receipt = folder / "receipt.json"
            args = [
                sys.executable,
                "-I",
                "-B",
                search.__file__,
                "--compiler",
                str(compiler),
                "--query",
                "recursion",
                "--scratch",
                name,
                "--verify",
                str(receipt),
            ]
            for data, code in ((wire, 0), (wire + b" ", 1)):
                receipt.write_bytes(data)
                result = subprocess.run(args, capture_output=True, timeout=60)
                self.assertEqual(result.returncode, code, result.stderr)
                self.assertEqual(
                    result.stdout, search.page(wire, None, 8192) if not code else b""
                )
