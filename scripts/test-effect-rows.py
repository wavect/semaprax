#!/usr/bin/env python3
"""Opt-in single-file callback effect-row end-to-end CLI regression."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")
SOURCE = """module ex;
permit { process.stderr.write, process.stdout.write }
@id("ex.apply") fn apply(f:fn(i64)->i64, x:i64)->i64 uses { callback.f } { f(x) }
@id("ex.pure") fn pure(x:i64)->i64 { x }
@id("ex.emit") fn emit(x:i64)->i64 uses { process.stdout.write } { println("out"); x }
@id("ex.warn") fn warn(x:i64)->i64 uses { process.stderr.write } { eprintln("err"); x }
@id("ex.main") fn main()->i64 uses { process.stderr.write, process.stdout.write } {
    let log = emit;
    let a = apply(pure, 1);
    println("first");
    let b = apply(log, 2);
    let c = apply(warn, 3);
    if a == 1 && b == 2 && c == 3 { 0 } else { 1 }
}
"""


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and TMPDIR and Path(TMPDIR).is_absolute(),
    "absolute SPX and TMPDIR required",
)
class EffectRows(unittest.TestCase):
    def test_callable_parameter_shadows_printing_global(self):
        shadow = SOURCE.replace(
            '@id("ex.apply")',
            '@id("ex.shadow") fn f(x:i64)->i64 uses { process.stdout.write } '
            '{ println("wrong"); x }\n@id("ex.apply")',
            1,
        )
        with tempfile.TemporaryDirectory(prefix="effect-shadow-", dir=TMPDIR) as work:
            root = Path(work).resolve()
            source = root / "shadow.spx"
            source.write_text(shadow)

            def run(*args, ok=True):
                out = subprocess.run(
                    [SPX, *map(str, args)], cwd=root, capture_output=True, timeout=120
                )
                self.assertEqual(
                    out.returncode == 0, ok, (args, out.stdout, out.stderr)
                )
                return out

            before = json.loads(run("graph", source).stdout)
            run("fmt", source)
            canonical = source.read_bytes()
            run("fmt", source)
            self.assertEqual(source.read_bytes(), canonical)
            self.assertEqual(json.loads(run("graph", source).stdout), before)
            rows = {
                r["callback_id"]: r
                for r in before["effect_instances"]
                if r["template_id"] == "ex.apply"
            }
            self.assertEqual(rows["ex.pure"]["effects"], [])
            self.assertEqual(rows["ex.emit"]["effects"], ["process.stdout.write"])
            self.assertEqual(rows["ex.warn"]["effects"], ["process.stderr.write"])
            for args in (("run", source), ("run", source, "--native")):
                result = run(*args)
                self.assertEqual(result.stdout, b"first\nout\n")
                self.assertEqual(result.stderr, b"err\n")
            invalid = (
                shadow.replace("permit {", "permit { process.args.read,", 1)
                .replace(
                    '@id("ex.pure")',
                    '@id("ex.arg") fn arg(x:i64)->i64 uses { process.args.read } '
                    '{ let n = args_len(); x }\n@id("ex.pure")',
                    1,
                )
                .replace("apply(pure, 1)", "apply(arg, 1)", 1)
            )
            source.write_text(invalid)
            denied = run("check", source, ok=False)
            self.assertIn(b"SPX-E102", denied.stderr)
            self.assertIn(b"process.args.read", denied.stderr)

    def test_graph_format_docs_and_backends(self):
        with tempfile.TemporaryDirectory(prefix="effect-rows-", dir=TMPDIR) as work:
            root = Path(work).resolve()
            source = root / "effects.spx"
            source.write_text(SOURCE)

            def run(*args, ok=True):
                out = subprocess.run(
                    [SPX, *map(str, args)], cwd=root, capture_output=True, timeout=120
                )
                if ok:
                    self.assertEqual(out.returncode, 0, (args, out.stdout, out.stderr))
                else:
                    self.assertNotEqual(
                        out.returncode, 0, (args, out.stdout, out.stderr)
                    )
                return out

            before = run("graph", source).stdout
            run("fmt", source)
            canonical = source.read_bytes()
            run("fmt", source)
            self.assertEqual(source.read_bytes(), canonical)
            run("check", source)
            graph = json.loads(run("graph", source).stdout)
            self.assertEqual(graph, json.loads(before))
            self.assertNotIn(b"_spx_bound_", canonical)
            self.assertNotIn(b"#callback[", canonical)
            rows = graph["effect_instances"]
            selected = {
                row["callback_id"]: row
                for row in rows
                if row["template_id"] == "ex.apply"
            }
            self.assertEqual(set(selected), {"ex.pure", "ex.emit", "ex.warn"})
            self.assertEqual(selected["ex.pure"]["effects"], [])
            self.assertEqual(selected["ex.emit"]["effects"], ["process.stdout.write"])
            self.assertEqual(selected["ex.warn"]["effects"], ["process.stderr.write"])
            self.assertEqual(len({row["instance_id"] for row in selected.values()}), 3)
            self.assertTrue(all(row["instance_id"] for row in selected.values()))
            docs = json.loads(run("doc", source, "--json").stdout)
            self.assertIn("ex.apply", json.dumps(docs))
            self.assertIn("callback.f", json.dumps(docs))
            markdown = run("doc", source).stdout.decode()
            for row in selected.values():
                self.assertIn(row["instance_id"], json.dumps(docs))
                self.assertIn(row["instance_id"], markdown)
            for args in [("run", source), ("run", source, "--native")]:
                out = run(*args)
                self.assertEqual(out.stdout, b"first\nout\n")
                self.assertEqual(out.stderr, b"err\n")

            def wasm(label):
                web = root / label
                run("build", source, "--target", "web", "-o", web)
                probe = web / "probe.mjs"
                probe.write_text("""import {readFile} from 'node:fs/promises';
import {instantiateBytes, semanticStatus} from './semaprax.js';
const {instance, output} = await instantiateBytes(await readFile('./app.wasm'));
let result;
try {
  result = String(instance.exports.semaprax_main());
} catch (error) {
  const status = semanticStatus(error);
  if (!status) throw error;
  result = [status.domain_id, status.code];
}
const {stdout, stderr} = output();
const text = bytes => new TextDecoder('utf-8', {fatal:true}).decode(bytes);
console.log(JSON.stringify([result, text(stdout), text(stderr)]));
""")
                out = subprocess.run(
                    ["node", probe], cwd=web, capture_output=True, timeout=30
                )
                self.assertEqual(out.returncode, 0, out.stderr)
                return json.loads(out.stdout)

            self.assertEqual(wasm("success"), ["0", "first\nout\n", "err\n"])
            implicit = SOURCE.replace(
                " uses { process.stderr.write, process.stdout.write }", ""
            )
            self.assertNotEqual(implicit, SOURCE)
            source.write_text(implicit)
            self.assertEqual(
                json.loads(run("graph", source).stdout)["effect_instances"], rows
            )
            run("fmt", source)
            self.assertIn(
                "uses { process.stderr.write, process.stdout.write }",
                source.read_text(),
            )
            self.assertEqual(wasm("inferred"), ["0", "first\nout\n", "err\n"])
            failure = SOURCE.replace('println("out"); x', 'println("out"); x / (x - x)')
            source.write_text(failure)
            for args in [("run", source), ("run", source, "--native")]:
                out = run(*args, ok=False)
                self.assertEqual(out.returncode, 1)
                self.assertEqual(out.stdout, b"first\nout\n")
                self.assertNotIn(b"err\n", out.stderr)
                self.assertIn(b"arithmetic", out.stderr.lower())
            self.assertEqual(wasm("failure"), [["semaprax.arithmetic.v1", 4], "", ""])

            for invalid in [
                SOURCE.replace("callback.f", "callback.f, process.stderr.write"),
                SOURCE.replace("permit {", "permit { callback.f,"),
                SOURCE.replace("fn warn(x:i64)", "fn warn(x:bool)").replace(
                    'eprintln("err"); x', 'eprintln("err"); 0'
                ),
                SOURCE.replace("{ f(x) }", "{ let emit = x; f(x) }"),
                SOURCE.replace("callback.f", "callback.missing"),
                SOURCE.replace(
                    "apply(log, 2)", "apply(if true { log } else { log }, 2)"
                ),
                SOURCE.replace("let a =", "let leaked = log; let a ="),
                SOURCE.replace("let log =", "let mut log ="),
                SOURCE.replace("let log = emit;", "").replace(
                    "let c =", "let log = emit; let c ="
                ),
                SOURCE.replace("{ f(x) }", "{ let g = f; g(x) }"),
            ]:
                source.write_text(invalid)
                out = run("check", source, ok=False)
                self.assertIn(b"SPX-E160", out.stderr)
            # Pure function slots never accept an effectful function.
            source.write_text(
                SOURCE.replace("uses { callback.f }", "")
                .replace("let log = emit;", "")
                .replace("apply(log,", "apply(emit,")
            )
            out = run("check", source, ok=False)
            self.assertIn(b"SPX-T202", out.stderr)
            source.write_text(
                SOURCE.replace(
                    "fn main()->i64 uses { process.stderr.write, process.stdout.write }",
                    "fn main()->i64 uses { process.stdout.write }",
                )
            )
            out = run("check", source, ok=False)
            self.assertIn(b"SPX-E102", out.stderr)
            self.assertIn(b"process.stderr.write", out.stderr)


if __name__ == "__main__":
    unittest.main()
