#!/usr/bin/env python3
"""Opt-in bundled effectful list folding across interpreter, native and Wasm."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")
NODE = os.environ.get("NODE") or shutil.which("node") or ""
ROOT = Path(__file__).resolve().parent.parent
MANIFEST = (
    ROOT / "benchmarks/cross-language-v1/ailang/pipeline/bundled/semaprax.toml"
).read_text()
APP = """module consumer.app;
use function @id("std.list.fold_effect") from std.list as fold_effect;
permit { process.stdout.write }
@id("consumer.step") fn emit_digit(total:i64, value:i64)->i64 uses { process.stdout.write } {
    println("{}", value);
    total * 10 + value
}
@id("consumer.main") fn main()->i64 uses { process.stdout.write } {
    let input = vec_of<i64>(1, 2, 3);
    let empty = vec_with_capacity<i64>(0usize);
    let first = fold_effect(input, 0, emit_digit);
    let none = fold_effect(empty, 7, emit_digit);
    let second = fold_effect(input, 0, emit_digit);
    if first == 123 && second == 123 && none == 7 && vec_len<i64>(input) == 3usize { 0 } else { 1 }
}
"""
TESTS = """module consumer.tests;
@id("consumer.tests.main") fn main()->i64 { 0 }
"""
WASM = """import {readFile} from 'node:fs/promises';
import {instantiateBytes, semanticStatus} from './semaprax.js';
const {instance, output} = await instantiateBytes(await readFile('./app.wasm'));
let result;
try { result = String(instance.exports.semaprax_main()); }
catch (error) {
  const status = semanticStatus(error);
  if (!status) throw error;
  result = [status.domain_id, status.code];
}
const {stdout, stderr} = output();
const text = bytes => new TextDecoder('utf-8', {fatal:true}).decode(bytes);
if (Array.isArray(result)) {
  for (let i = 0; i < 32; ++i) {
    try { instance.exports.semaprax_main(); throw Error("missing failure"); }
    catch (error) {
      const status = semanticStatus(error);
      if (!status || status.domain_id !== result[0] || status.code !== result[1]) throw error;
    }
    const after = output();
    if (after.stdout.length || after.stderr.length)
      throw Error("failed call retained output");
  }
}
console.log(JSON.stringify([result, text(stdout), text(stderr)]));
"""


@unittest.skipUnless(
    all(p and Path(p).is_absolute() for p in (SPX, TMPDIR, NODE)),
    "absolute SPX, TMPDIR and Node required",
)
class ListEffects(unittest.TestCase):
    def test_effect_fold_order_reuse_and_first_failure(self):
        with tempfile.TemporaryDirectory(prefix="list-effects-", dir=TMPDIR) as work:
            root = Path(work).resolve()
            (root / "src").mkdir()
            (root / "semaprax.toml").write_text(MANIFEST)
            source = root / "src/app.spx"
            source.write_text(APP)
            (root / "src/tests.spx").write_text(TESTS)

            def run(*args, success=True, cwd=root):
                out = subprocess.run(
                    list(map(str, args)), cwd=cwd, capture_output=True, timeout=120
                )
                if success:
                    self.assertEqual(out.returncode, 0, (args, out.stdout, out.stderr))
                else:
                    self.assertNotEqual(
                        out.returncode, 0, (args, out.stdout, out.stderr)
                    )
                return out

            def wasm(label):
                site = root / label
                run(SPX, "build", ".", "--target", "web", "-o", site)
                (site / "probe.mjs").write_text(WASM)
                out = run(NODE, "probe.mjs", cwd=site)
                return json.loads(out.stdout)

            run(SPX, "fmt", ".")
            canonical = source.read_text()
            run(SPX, "check", ".")
            # graph accepts one module. Check the same callback and real
            # library declaration here, then execute the imported project.
            library = (ROOT / "std/list/src/list.spx").read_text()
            marker = '@id("std.list.fold_effect")'
            self.assertEqual(library.count(marker), 1)
            helper = marker + library.split(marker)[1].split('\n@id("', 1)[0]
            flat = root / "flat.spx"
            flat.write_text(
                APP.replace(
                    'use function @id("std.list.fold_effect") from std.list as fold_effect;\n',
                    "",
                ).replace('@id("consumer.step")', helper + '\n@id("consumer.step")')
            )
            graph = json.loads(run(SPX, "graph", flat).stdout)
            selected = [
                r
                for r in graph["effect_instances"]
                if r["template_id"] == "std.list.fold_effect"
                and r["callback_id"] == "consumer.step"
            ]
            self.assertEqual(len(selected), 1)
            self.assertEqual(selected[0]["effects"], ["process.stdout.write"])
            for args in [(SPX, "run", "."), (SPX, "run", ".", "--native")]:
                out = run(*args)
                self.assertEqual(out.stdout, b"1\n2\n3\n1\n2\n3\n")
                self.assertEqual(out.stderr, b"")
            self.assertEqual(wasm("good-site"), ["0", "1\n2\n3\n1\n2\n3\n", ""])

            wrong = canonical.replace(
                "total * 10 + value",
                "if value == 2 { 42 / (value - 2) } else { total * 10 + value }",
            )
            self.assertNotEqual(wrong, canonical)
            source.write_text(wrong)
            run(SPX, "fmt", ".")
            for args in [(SPX, "run", "."), (SPX, "run", ".", "--native")]:
                out = run(*args, success=False)
                self.assertEqual(out.returncode, 1)
                self.assertEqual(out.stdout, b"1\n2\n")
                self.assertIn(b"arithmetic", out.stderr.lower())
                self.assertNotIn(b"3\n", out.stdout)
            self.assertEqual(
                wasm("fault-site"), [["semaprax.arithmetic.v1", 4], "", ""]
            )


if __name__ == "__main__":
    unittest.main()
