"""Indexed traversal boundaries and non-speculative control flow."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

import generate as g
import diagnostics
from diagnostic_cases import GROUPS
from diagnostic_batch import batch, expand_batch


class Replay(unittest.TestCase):
    def test_exact_capture_and_expected_locations(self):
        capture = json.loads((g.HERE / "local-diagnostics.json").read_bytes())
        self.assertEqual(set(capture), set(GROUPS))
        for name, (schema, cases) in GROUPS.items():
            group = capture[name]
            report = group["report"]
            gen = g.Generator(g.Schema(g.encode(schema), diagnostics=True))
            gen.source()
            self.assertEqual(report["errors"], gen.rows)
            self.assertEqual(report["schema"], g.digest(g.encode(schema)))
            self.assertEqual(len(group["cases"]), len(cases))
            self.assertTrue(0 < group["steps"] <= 1_000_000)
            docs, results = [], []
            for (text, expected), row in zip(cases, group["cases"]):
                self.assertEqual(row["input"], text)
                words = []
                for rule, path, at, _ in expected:
                    code = report["errors"].index([rule, path])
                    words.append(code if code < 3 else code * 4096 + at)
                self.assertEqual(words, row["expected_words"])
                docs.append(text.encode())
                results.append(words + [0])
            wire = batch(report, docs, results)
            output = expand_batch(wire, report, report["binding"], docs)
            self.assertEqual(g.digest(wire), group["transfer"]["packet"])
            self.assertEqual(g.digest(output), group["transfer"]["output"])
            rendered = list(map(json.loads, output.splitlines()))
            self.assertEqual(len(rendered), len(cases))
            for (_, expected), row in zip(cases, rendered):
                self.assertEqual(
                    [
                        (e["keyword"], e["schemaPath"], e["offset"], e["instancePath"])
                        for e in row["errors"]
                    ],
                    expected,
                )
                self.assertFalse(row["truncated"])

    def test_profiles_and_messages(self):
        for schema, _ in GROUPS.values():
            old = g.Generator(g.Schema(g.encode(schema), annotations=True))
            indexed = g.Generator(g.Schema(g.encode(schema), diagnostics=True))
            self.assertNotIn(b"schema.generated.diagnose", old.source())
            self.assertIn(b"schema.generated.diagnose", indexed.source())
            self.assertEqual(indexed.rows, old.rows)
            for rule, _ in indexed.rows[1:]:
                self.assertIn(rule, diagnostics.MESSAGES)


@unittest.skipUnless(os.environ.get("SPX"), "SPX compiler required")
class Overflow(unittest.TestCase):
    def test_first_omitted_index_and_exact_boundary(self):
        compiler = Path(os.environ["SPX"]).resolve()
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            _, report = g.compile_module(
                b'{"items":false}', compiler, folder, diagnostics=True
            )
            code = report["errors"].index(["false", "/items"])
            app = folder / "app"
            for count in (64, 65):
                doc = ("[" + ",".join(["0"] * count) + "]").encode()
                literal = ", ".join(f"{n}u8" for n in doc)
                program = f"""module schema.app;
use function @id("schema.generated.diagnose") from schema.generated as diagnose;

@id("schema.app.main")
fn main() -> i64
{{
    let raw = [{literal}];
    let input = array_as_slice(raw);
    diagnose(input, 64)
}}
"""
                (app / "src/app.spx").write_text(program, encoding="utf-8")
                value = subprocess.check_output(
                    [compiler, "run", app],
                    timeout=60,
                    cwd=folder,
                    env={"HOME": work, "TMPDIR": work, "LC_ALL": "C"},
                )
                self.assertEqual(int(value), code * 4096 + 129 if count == 65 else 0)
