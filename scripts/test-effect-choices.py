#!/usr/bin/env python3
"""Opt-in checked effect-choice metadata and cross-backend runtime regression."""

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
SECRET = "secret-choice-payload"
SOURCE = """module ex;
permit { process.stdout.write }
@id("ex.apply") fn apply(f:fn(i64)->i64, x:i64)->i64 uses { callback.f } { f(x) }
@id("ex.pure") fn pure(x:i64)->i64 { x + 1 }
@id("ex.emit") fn emit(x:i64)->i64 uses { process.stdout.write } { println("secret-choice-payload"); x + 2 }
@id("ex.condition") fn condition(flag:bool)->bool uses { process.stdout.write } { println("condition"); flag }
@id("ex.argument") fn argument(x:i64)->i64 uses { process.stdout.write } { println("argument"); x }
@id("ex.choose") fn choose(flag:bool, x:i64)->i64 uses { process.stdout.write } {
    let chosen = if condition(flag) { pure } else { emit };
    apply(chosen, argument(x))
}
@id("ex.main") fn main()->i64 uses { process.stdout.write } {
    let a = choose(true, 10);
    let b = choose(false, 20);
    if a == 11 && b == 22 { 0 } else { 1 }
}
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
console.log(JSON.stringify([result, text(stdout), text(stderr)]));
"""


@unittest.skipUnless(
    all(p and Path(p).is_absolute() for p in (SPX, TMPDIR, NODE)),
    "absolute SPX, TMPDIR and Node required",
)
class EffectChoices(unittest.TestCase):
    def test_choice_graph_execution_and_refusals(self):
        with tempfile.TemporaryDirectory(prefix="effect-choices-", dir=TMPDIR) as work:
            root = Path(work).resolve()
            source = root / "choice.spx"
            source.write_text(SOURCE)

            def run(*args, success=True):
                out = subprocess.run(
                    list(map(str, args)), cwd=root, capture_output=True, timeout=120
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
                run(SPX, "build", source, "--target", "web", "-o", site)
                (site / "probe.mjs").write_text(WASM)
                out = subprocess.run(
                    [NODE, "probe.mjs"], cwd=site, capture_output=True, timeout=120
                )
                self.assertEqual(out.returncode, 0, (out.stdout, out.stderr))
                return json.loads(out.stdout)

            before = json.loads(run(SPX, "graph", source).stdout)
            run(SPX, "fmt", source)
            canonical = source.read_bytes()
            run(SPX, "fmt", source)
            self.assertEqual(source.read_bytes(), canonical)
            run(SPX, "check", source)
            graph = json.loads(run(SPX, "graph", source).stdout)
            self.assertEqual(graph, before)
            self.assertNotIn(b"_spx_bound_", canonical)
            rows = {
                r["callback_id"]: r
                for r in graph["effect_instances"]
                if r["template_id"] == "ex.apply"
            }
            self.assertEqual(set(rows), {"ex.pure", "ex.emit"})
            choices = [c for row in rows.values() for c in row.get("choices", [])]
            self.assertEqual(len(choices), 1)
            for choice in choices:
                self.assertEqual(choice["caller_id"], "ex.choose")
                self.assertTrue(choice["binding"])
                self.assertEqual(choice["then_callback_id"], "ex.pure")
                self.assertEqual(choice["else_callback_id"], "ex.emit")
                self.assertEqual(choice["effects"], ["process.stdout.write"])
            doc = run(SPX, "doc", source).stdout.decode()
            self.assertIn("union", doc.lower())
            documented = json.loads(run(SPX, "doc", source, "--json").stdout)
            self.assertIn(
                "ex.pure or ex.emit with effect union { process.stdout.write }",
                json.dumps(documented),
            )
            self.assertIn("process.stdout.write", doc)
            expected = (
                b"condition\nargument\ncondition\nargument\nsecret-choice-payload\n"
            )
            for args in [(SPX, "run", source), (SPX, "run", source, "--native")]:
                out = run(*args)
                self.assertEqual(out.stdout, expected)
                self.assertEqual(out.stderr, b"")
            self.assertEqual(wasm("good-site"), ["0", expected.decode(), ""])

            # The failing pure branch must not run when the other branch is selected.
            # Keep an owned value live across the selected fault. The
            # cleanup must preserve the arithmetic failure and buffered output.
            fault = SOURCE.replace(
                "x + 1",
                'let held = "live"; let value = 42 / (x - x); value + string_len(held)',
            )
            one = """    let b = choose(false, 20);
    if b == 22 { 0 } else { 1 }"""
            both = """    let a = choose(true, 10);
    let b = choose(false, 20);
    if a == 11 && b == 22 { 0 } else { 1 }"""
            unselected = fault.replace(both, one)
            self.assertNotEqual(unselected, fault)
            source.write_text(unselected)
            for args in [(SPX, "run", source), (SPX, "run", source, "--native")]:
                self.assertEqual(
                    run(*args).stdout, b"condition\nargument\nsecret-choice-payload\n"
                )
            self.assertEqual(
                wasm("unselected-site"),
                ["0", "condition\nargument\nsecret-choice-payload\n", ""],
            )
            selected = fault.replace(both, "    choose(true, 20)")
            source.write_text(selected)
            for args in [(SPX, "run", source), (SPX, "run", source, "--native")]:
                out = run(*args, success=False)
                self.assertEqual(out.stdout, b"condition\nargument\n")
                self.assertNotIn(SECRET.encode(), out.stdout + out.stderr)
                self.assertIn(b"arithmetic", out.stderr.lower())
            self.assertEqual(
                wasm("selected-site"), [["semaprax.arithmetic.v1", 4], "", ""]
            )

            # Avoid any other effect in the caller so an effect from the
            # never-selected target alone must still be authorized.
            silent = SOURCE.replace("condition(flag)", "flag").replace(
                "argument(x)", "x"
            )
            silent = silent.replace("choose(false, 20)", "choose(true, 20)").replace(
                "b == 22", "b == 21"
            )
            # Without a written uses list, both callback edges participate
            # in inference, including the target that is never selected.
            source.write_text(silent.replace("uses { process.stdout.write }", ""))
            inferred = json.loads(run(SPX, "graph", source).stdout)
            self.assertEqual(inferred["effect_instances"], graph["effect_instances"])
            run(SPX, "fmt", source)
            self.assertEqual(json.loads(run(SPX, "graph", source).stdout), inferred)
            self.assertEqual(run(SPX, "run", source).stdout, b"")
            inferred_both = (
                SOURCE.replace(" uses { process.stdout.write }", "")
                .replace("condition(flag)", "flag")
                .replace("argument(x)", "x")
            )
            source.write_text(inferred_both)
            for args in [(), ("--native",)]:
                self.assertEqual(
                    run(SPX, "run", source, *args).stdout, (SECRET + "\n").encode()
                )
            self.assertEqual(wasm("inferred-site"), ["0", SECRET + "\n", ""])
            # A missing host grant fails before even the first output,
            # including when neither execution would select the reader.
            hosted = silent.replace("permit {", "permit { process.environment.read,")
            hosted = hosted.replace(
                'println("secret-choice-payload");',
                'let val = env_get_or("SPX_CHOICE", "none"); println(val);',
            )
            for signature in (
                "fn emit(x:i64)->i64",
                "fn choose(flag:bool, x:i64)->i64",
                "fn main()->i64",
            ):
                hosted = hosted.replace(
                    signature + " uses {",
                    signature + " uses { process.environment.read,",
                )
            for signature in ("fn choose(flag:bool, x:i64)->i64", "fn main()->i64"):
                restricted = hosted.replace(
                    signature + " uses { process.environment.read,",
                    signature + " uses {",
                )
                self.assertNotEqual(restricted, hosted)
                source.write_text(restricted)
                denied = run(SPX, "check", source, success=False)
                self.assertIn(b"SPX-E102", denied.stderr)
                self.assertIn(b"process.environment.read", denied.stderr)
                self.assertNotIn(b"_spx_bound_", denied.stderr)
                if "choose" in signature:
                    self.assertIn(b"apply(emit)", denied.stderr)
            source.write_text(
                hosted.replace("permit { process.environment.read,", "permit {")
            )
            missing = run(SPX, "check", source, success=False)
            self.assertIn(b"SPX-E101", missing.stderr)
            source.write_text(
                hosted.replace("let a = choose", 'println("started"); let a = choose')
            )
            run(SPX, "check", source)
            for args in [(), ("--native",)]:
                denied = run(SPX, "run", source, *args, success=False)
                self.assertEqual((denied.returncode, denied.stdout), (2, b""))
                self.assertIn(b"--allow-env", denied.stderr)
                granted = run(SPX, "run", source, *args, "--allow-env", "SPX_CHOICE")
                self.assertEqual(granted.stdout, b"started\n")
            source.write_text(
                hosted.replace(
                    " uses { process.environment.read, process.stdout.write }", ""
                )
            )
            projected = json.loads(run(SPX, "graph", source).stdout)
            inferred_choices = [
                c
                for row in projected["effect_instances"]
                for c in row.get("choices", [])
            ]
            self.assertEqual(
                inferred_choices[0]["effects"],
                ["process.environment.read", "process.stdout.write"],
            )
            self.assertIn(b"--allow-env", run(SPX, "run", source, success=False).stderr)
            # A later write must not re-evaluate the earlier selector.
            saved = silent.replace(
                "let chosen = if flag", "let mut copy = flag; let chosen = if copy"
            ).replace("apply(chosen, x)", "copy = false; apply(chosen, x)")
            source.write_text(saved)
            self.assertEqual(run(SPX, "run", source).stdout, b"")
            nested = "x"
            for _ in range(15):
                nested = f"apply(chosen, {nested})"
            for bad in [
                silent.replace("apply(chosen, x)", nested),
                silent.replace("else { emit }", "else { unknown }"),
                silent.replace(
                    "apply(chosen, x)", "let escaped = chosen; apply(chosen, x)"
                ),
                silent.replace("apply(chosen, x)", "chosen = pure; apply(chosen, x)"),
                silent.replace("let chosen =", "let emit = pure; let chosen ="),
            ]:
                self.assertNotEqual(bad, silent)
                source.write_text(bad)
                self.assertIn(
                    b"SPX-E160", run(SPX, "check", source, success=False).stderr
                )

            for invalid in [
                SOURCE.replace("uses { callback.f }", ""),
                SOURCE.replace(
                    'fn emit(x:i64)->i64 uses { process.stdout.write } { println("secret-choice-payload"); x + 2 }',
                    'fn emit(x:bool)->i64 uses { process.stdout.write } { println("secret-choice-payload"); 0 }',
                ),
                SOURCE.replace("let chosen = if", "let mut chosen = if"),
                SOURCE.replace(
                    "    apply(chosen, argument(x))",
                    "    if chosen { 0 } else { apply(chosen, argument(x)) }",
                ),
                SOURCE.replace(
                    "    let chosen = if condition(flag) { pure } else { emit };\n    apply(chosen, argument(x))",
                    "    apply(if condition(flag) { pure } else { emit }, argument(x))",
                ),
            ]:
                self.assertNotEqual(invalid, SOURCE)
                source.write_text(invalid)
                out = run(SPX, "check", source, success=False)
                self.assertEqual(out.stdout, b"")
                self.assertNotIn(SECRET.encode(), out.stderr)


if __name__ == "__main__":
    unittest.main()
