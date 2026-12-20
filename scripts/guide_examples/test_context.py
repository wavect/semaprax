"""Controls for compiler-bound lessons, sections and historical comparison."""

import json
import os
import subprocess
import sys
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import compare
import context
import search

GUIDE = b"""# Heading
Intro text.

```semaprax
module x;
```

<!-- expect: SPX-P220 -->
```semaprax
invalid
```

## Child
More text.

# Next
Stop here.
"""


def fake(argv, work, limit=search.MAX_GUIDE):
    if argv[1:4] == ["help", "language", "all"]:
        return 0, GUIDE, b""
    if argv[1] == "fmt":
        return 0, b"", b""
    source = (work / "example.spx").read_bytes()
    if source == b"invalid\n":
        return (
            1,
            search.encode(
                dict(
                    path="example.spx",
                    severity="error",
                    code="SPX-P220",
                    location=None,
                    message="bad",
                    help=None,
                )
            ),
            b"",
        )
    return (
        0,
        search.encode(
            dict(status="verified", path="example.spx", revision="sha256:" + "a" * 64)
        ),
        b"",
    )


class ContextControls(unittest.TestCase):
    def setUp(self):
        root = os.environ.get("SEMAPRAX_EDITOR_BUFFER_TMP") or os.environ.get("TMPDIR")
        if not root:
            self.skipTest("set SSD scratch directory")
        self.temp = tempfile.TemporaryDirectory(dir=root)
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name).resolve()
        self.compiler = self.root / "compiler"
        self.compiler.write_bytes(b"fixture compiler")
        self.source = self.root / "input.spx"
        self.source.write_bytes(b"invalid\n")

    def test_section_is_complete_and_checks_all_examples(self):
        doc = json.loads(
            context.generate(self.compiler, self.root, title="Heading", run=fake)
        )
        self.assertIn("## Child", doc["section"])
        self.assertNotIn("# Next", doc["section"])
        self.assertEqual([x["expected"] for x in doc["rows"]], [None, "SPX-P220"])
        self.assertEqual(doc["authority"], "none")
        with self.assertRaisesRegex(ValueError, "ambiguous"):
            context.section(GUIDE + b"# Heading\n", "Heading")
        with self.assertRaisesRegex(ValueError, "unterminated"):
            context.section(GUIDE + b"```\n", "Heading")

    def test_diagnostic_binding_and_drift(self):
        doc = json.loads(
            context.generate(
                self.compiler, self.root, source=self.source, code="SPX-P220", run=fake
            )
        )
        self.assertEqual(doc["source_sha256"], search.digest(b"invalid\n"))
        self.assertEqual([r["expected"] for r in doc["rows"]], [None, "SPX-P220"])
        with self.assertRaisesRegex(ValueError, "requested error"):
            context.generate(
                self.compiler, self.root, source=self.source, code="SPX-P106", run=fake
            )
        calls = 0

        def drift(argv, work, limit=search.MAX_GUIDE):
            nonlocal calls
            if argv[1:4] == ["help", "language", "all"]:
                calls += 1
                if calls == 2:
                    self.source.write_bytes(b"edited\n")
            return fake(argv, work, limit)

        with self.assertRaisesRegex(ValueError, "drift"):
            context.generate(
                self.compiler, self.root, source=self.source, code="SPX-P220", run=drift
            )

    def test_ambiguous_diagnostic_headings_refuse(self):
        duplicate = (
            GUIDE + b"# Other\n<!-- expect: SPX-P220 -->\n```semaprax\ninvalid\n```\n"
        )

        def ambiguous(argv, work, limit=search.MAX_GUIDE):
            if argv[1:4] == ["help", "language", "all"]:
                return 0, duplicate, b""
            return fake(argv, work, limit)

        with self.assertRaisesRegex(ValueError, "ambiguous diagnostic"):
            context.generate(
                self.compiler,
                self.root,
                source=self.source,
                code="SPX-P220",
                run=ambiguous,
            )

    def test_guide_rules_match_whole_diagnostic_codes_only(self):
        guide = b"""## Habits from other languages: diagnostic index
| one|SPX-P220|first|
| unrelated|SPX-P2200|never|
| two|`SPX-P106`, `SPX-P220`|second|
```
| code|SPX-P220|never|
```
## Outside
| outside|SPX-P220|never|
"""
        self.assertEqual(
            [r["guidance"] for r in context.related_rules(guide, "SPX-P220")],
            ["first", "second"],
        )
        self.assertEqual(context.related_rules(guide, "SPX-P221"), [])

    def test_malformed_and_duplicate_diagnostic_responses_refuse(self):
        valid = search.encode(
            dict(
                path="example.spx",
                severity="error",
                code="SPX-P220",
                location=None,
                message="bad",
                help=None,
            )
        )
        for response in (
            b"not json\n",
            b'{"code":"SPX-P220","code":"SPX-P220"}\n',
            valid + search.encode(dict(status="verified")),
            valid + valid,
            valid.replace(b'"help":null', b'"help":{}'),
            valid.replace(b'"error"', b'"warning"'),
        ):
            with self.subTest(response=response):
                try:
                    codes = context.diagnostic_codes(1, response, b"")
                except ValueError:
                    continue
                self.assertNotIn("SPX-P220", codes)

    def test_comparison_all_examples_removed(self):
        old = search.generate(
            self.compiler, "module x", "positive", self.root, run=fake
        )

        def empty_guide(argv, work, limit=search.MAX_GUIDE):
            if argv[1:4] == ["help", "language", "all"]:
                return 0, b"# Guide\nNo examples remain.\n", b""
            return fake(argv, work, limit)

        doc = json.loads(
            compare.compare(old, self.compiler, self.root, run=empty_guide)
        )
        self.assertEqual(len(doc["changes"]), 1)
        self.assertIsNotNone(doc["changes"][0]["before"])
        self.assertIsNone(doc["changes"][0]["after"])
        with self.assertRaisesRegex(ValueError, "no embedded examples"):
            search.generate(
                self.compiler, "module x", "positive", self.root, run=empty_guide
            )

    def test_comparison_additions_removals_heading_and_expectation(self):
        old = search.generate(
            self.compiler, "invalid", "diagnostic", self.root, run=fake
        )
        baseline = json.loads(old)
        for kind in ("add", "remove", "heading", "expectation"):
            current = json.loads(old)
            if kind == "add":
                row = dict(current["rows"][0], ordinal=5)
                current["rows"].append(row)
            elif kind == "remove":
                current["rows"] = []
            elif kind == "heading":
                current["rows"][0]["heading"] = "Changed heading"
            else:
                current["rows"][0]["expected"] = "SPX-P203"
            current["total"] = len(current["rows"])
            with (
                self.subTest(kind=kind),
                patch.object(search, "generate", return_value=search.encode(current)),
            ):
                result = json.loads(compare.compare(old, self.compiler, self.root))
                self.assertTrue(result["changes"])
                if kind == "add":
                    self.assertIsNone(result["changes"][-1]["before"])
                if kind == "remove":
                    self.assertIsNone(result["changes"][0]["after"])
                if kind == "heading":
                    self.assertEqual(
                        result["changes"][0]["after"]["heading"], "Changed heading"
                    )
                if kind == "expectation":
                    self.assertEqual(
                        result["changes"][0]["after"]["expected"], "SPX-P203"
                    )
        self.assertEqual(baseline["rows"][0]["expected"], "SPX-P220")

    def test_historical_query_and_provenance_validation(self):
        original = json.loads(
            search.generate(self.compiler, "module x", "positive", self.root, run=fake)
        )
        for mutation in (
            "query",
            "row_query",
            "compiler",
            "guide",
            "digest",
            "ordinal",
            "source",
        ):
            doc = json.loads(search.encode(original))
            if mutation == "query":
                doc["query"] = ""
            elif mutation == "row_query":
                doc["query"] = "not present"
            elif mutation == "compiler":
                doc["compiler"] = "bogus"
            elif mutation == "guide":
                doc["guide"] = "bogus"
            elif mutation == "digest":
                doc["rows"][0]["source_sha256"] = "sha256:" + "0" * 64
            elif mutation == "ordinal":
                doc["rows"][0]["ordinal"] = -1
            else:
                doc["rows"][0]["source"] = "module x;"
                doc["rows"][0]["source_sha256"] = search.digest(b"module x;")
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                compare.historical(search.encode(doc))

    def test_comparison_historical_data_and_fresh_current(self):
        old = search.generate(
            self.compiler, "module x", "positive", self.root, run=fake
        )
        unchanged = json.loads(compare.compare(old, self.compiler, self.root, run=fake))
        self.assertEqual(unchanged["changes"], [])
        doc = json.loads(old)
        doc["rows"][0]["heading"] = "Earlier heading"
        changed = json.loads(
            compare.compare(search.encode(doc), self.compiler, self.root, run=fake)
        )
        self.assertEqual(changed["changes"][0]["before"]["heading"], "Earlier heading")
        self.assertIn("historical_receipt_is_untrusted", changed["nonclaims"])
        doc["rows"][0]["source"] = "tampered"
        with self.assertRaisesRegex(ValueError, "historical row"):
            compare.compare(search.encode(doc), self.compiler, self.root, run=fake)
        with self.assertRaises(ValueError):
            compare.historical(b'{"schema":"x","schema":"y"}\n')


@unittest.skipUnless(os.getenv("SPX"), "set SPX for live guide checks")
class InstalledContext(unittest.TestCase):
    def test_live_error_and_section(self):
        root = os.environ.get("SEMAPRAX_EDITOR_BUFFER_TMP") or os.environ.get("TMPDIR")
        if not root:
            self.skipTest("set SSD scratch directory")
        compiler = Path(os.environ["SPX"])
        with tempfile.TemporaryDirectory(dir=root) as temp:
            scratch = Path(temp).resolve()
            bad = json.loads(
                search.generate(compiler, "bad.constructor", "diagnostic", scratch)
            )
            source = scratch / "input.spx"
            source.write_text(bad["rows"][0]["source"])
            lesson = json.loads(
                context.generate(compiler, scratch, source=source, code="SPX-P220")
            )
            self.assertTrue(
                any(row["expected"] == "SPX-P220" for row in lesson["rows"])
            )
            self.assertTrue(lesson["diagnostics"][0]["message"])
            self.assertIn("vec_of<T>", lesson["related_rules"][0]["guidance"])
            section = json.loads(
                context.generate(compiler, scratch, title="Bounded recursion")
            )
            self.assertIn("triangular", section["section"])
            self.assertTrue(section["rows"])
            wire = context.generate(compiler, scratch, title="Bounded recursion")
            receipt = scratch / "section.json"
            receipt.write_bytes(wire)
            command = [
                sys.executable,
                "-I",
                "-B",
                str(Path(context.__file__).resolve()),
                "--compiler",
                str(compiler),
                "--scratch",
                str(scratch),
                "--section",
                "Bounded recursion",
                "--max-bytes",
                str(len(wire)),
                "--verify",
                str(receipt),
            ]
            ok = subprocess.run(command, capture_output=True, timeout=120)
            self.assertEqual(ok.returncode, 0, ok.stderr)
            self.assertEqual(ok.stdout, wire)
            compact = context.generate(
                compiler, scratch, title="Bounded recursion", compact=True
            )
            small = json.loads(compact)
            self.assertEqual(small["section"], section["section"])
            self.assertEqual(
                small["rows"],
                [
                    {k: v for k, v in row.items() if k != "source"}
                    for row in search.extract(small["section"].encode())
                ],
            )
            self.assertLess(len(compact), len(wire))
            wrong = subprocess.run(
                command + ["--compact"], capture_output=True, timeout=120
            )
            self.assertNotEqual(wrong.returncode, 0)
            self.assertEqual(wrong.stdout, b"")
            receipt.write_bytes(compact)
            replay = subprocess.run(
                command + ["--compact"], capture_output=True, timeout=120
            )
            self.assertEqual(replay.returncode, 0, replay.stderr)
            self.assertEqual(replay.stdout, compact)
            receipt.write_bytes(wire + b" ")
            stale = subprocess.run(command, capture_output=True, timeout=120)
            self.assertNotEqual(stale.returncode, 0)
            self.assertEqual(stale.stdout, b"")
            receipt.write_bytes(wire)
            command[command.index(str(len(wire)))] = str(len(wire) - 1)
            small = subprocess.run(command, capture_output=True, timeout=120)
            self.assertNotEqual(small.returncode, 0)
            self.assertEqual(small.stdout, b"")
            before = search.generate(compiler, "recursion", "positive", scratch)
            self.assertEqual(
                json.loads(compare.compare(before, compiler, scratch))["changes"], []
            )
            history = scratch / "historical.json"
            history.write_bytes(before)
            compared = subprocess.run(
                [
                    sys.executable,
                    "-I",
                    "-B",
                    str(Path(compare.__file__).resolve()),
                    "--compiler",
                    str(compiler),
                    "--scratch",
                    str(scratch),
                    "--historical",
                    str(history),
                    "--max-bytes",
                    "65536",
                ],
                capture_output=True,
                timeout=120,
            )
            self.assertEqual(compared.returncode, 0, compared.stderr)
            comparison = json.loads(compared.stdout)
            self.assertEqual(comparison["changes"], [])
            self.assertEqual(comparison["historical_receipt"], search.digest(before))
            self.assertEqual(comparison["current_receipt"], search.digest(before))
