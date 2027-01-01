#!/usr/bin/env python3
"""Opt-in named callable composition and scalar snapshot backend regression."""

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
SOURCE = """module compose;
@id("compose.inc") fn inc(x:i64)->i64 requires x >= 0 { x + 1 }
@id("compose.dec") fn dec(x:i64)->i64 requires x >= 0 { x - 1 }
@id("compose.main") fn main()->i64 {
    let op = inc;
    let mut offset = 2;
    let composed = fn(x:i64)->i64 { op(x) + offset };
    offset = 99;
    composed(40) + composed(0) + op(1)
}
"""
WASM = """import {readFile} from 'node:fs/promises';
import {instantiateBytes} from './semaprax.js';
const {instance} = await instantiateBytes(await readFile('./app.wasm'));
const expected = BigInt(process.argv[2]);
for (let i=0; i<3; i++) {
  const value = instance.exports.semaprax_main();
  if (value !== expected) throw Error(`wrong result: ${value}`);
}
console.log(String(expected));
"""


@unittest.skipUnless(
    all(p and Path(p).is_absolute() for p in (SPX, TMPDIR, NODE)),
    "absolute SPX, TMPDIR and Node required",
)
class ClosureComposition(unittest.TestCase):
    def test_named_alias_snapshot_graph_and_backends(self):
        with tempfile.TemporaryDirectory(
            prefix="closure-composition-", dir=TMPDIR
        ) as work:
            root = Path(work).resolve()
            source = root / "compose.spx"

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

            revisions = []
            for alias, expected in [("inc", 48), ("dec", 42)]:
                with self.subTest(alias=alias):
                    source.write_text(
                        SOURCE.replace("let op = inc;", f"let op = {alias};")
                    )
                    run(SPX, "fmt", source)
                    formatted = source.read_bytes()
                    self.assertIn(f"let op = {alias};".encode(), formatted)
                    self.assertIn(b"op(x)", formatted)
                    run(SPX, "fmt", source)
                    self.assertEqual(source.read_bytes(), formatted)
                    run(SPX, "check", source)
                    graph = json.loads(run(SPX, "graph", source).stdout)
                    revisions.append(graph["revision"])
                    definitions = graph["closure_definitions"]
                    self.assertEqual(len(definitions), 1)
                    body = json.dumps(definitions[0], sort_keys=True)
                    self.assertIn("compose." + alias, body)
                    self.assertNotIn(
                        "compose." + ("dec" if alias == "inc" else "inc"), body
                    )
                    trace = json.loads(
                        run(
                            SPX,
                            "interpret",
                            source,
                            "--function",
                            "compose.main",
                            "--contract-trace",
                        ).stdout
                    )
                    self.assertEqual(trace["dropped"], 0)
                    self.assertEqual(
                        trace["outcome"], {"kind": "returned", "value": expected}
                    )
                    self.assertEqual(
                        [
                            (e["function"], e["phase"], e["outcome"])
                            for e in trace["events"]
                        ],
                        [("compose." + alias, "requires", "passed")] * 3,
                    )
                    for args in [
                        (SPX, "run", source),
                        (SPX, "run", source, "--native"),
                    ]:
                        self.assertEqual(run(*args).stdout, f"{expected}\n".encode())
                    site = root / ("web-" + alias)
                    run(SPX, "build", source, "--target", "web", "-o", site)
                    (site / "probe.mjs").write_text(WASM)
                    result = subprocess.run(
                        [NODE, "probe.mjs", str(expected)],
                        cwd=site,
                        capture_output=True,
                        timeout=120,
                    )
                    self.assertEqual(
                        result.returncode, 0, (result.stdout, result.stderr)
                    )
                    self.assertEqual(result.stdout, f"{expected}\n".encode())

            self.assertNotEqual(revisions[0], revisions[1])

            escaped = """module compose;
@id("compose.inc") fn inc(x:i64)->i64 { x + 1 }
@id("compose.make") fn make(k:i64)->fn(i64)->i64 {
    let op = inc;
    let composed = fn(x:i64)->i64 { op(x) + k };
    composed
}
@id("compose.main") fn main()->i64 {
    let f = make(2);
    f(40) + f(0)
}
"""
            source.write_text(escaped)
            run(SPX, "fmt", source)
            run(SPX, "check", source)
            for args in [(SPX, "run", source), (SPX, "run", source, "--native")]:
                self.assertEqual(run(*args).stdout, b"46\n")
            site = root / "web-escaped"
            run(SPX, "build", source, "--target", "web", "-o", site)
            (site / "probe.mjs").write_text(WASM)
            result = subprocess.run(
                [NODE, "probe.mjs", "46"], cwd=site, capture_output=True, timeout=120
            )
            self.assertEqual(result.returncode, 0, (result.stdout, result.stderr))
            self.assertEqual(result.stdout, b"46\n")

            cycle = """module compose;
@id("compose.driver") fn driver(n:i64)->i64 {
    let op = loop_back;
    let offset = 1;
    let composed = fn(x:i64)->i64 { op(x) + offset };
    if n == 0 { 0 } else { composed(n - 1) }
}
@id("compose.loop_back") fn loop_back(n:i64)->i64 { driver(n) }
@id("compose.main") fn main()->i64 { driver(2) }
"""
            source.write_text(cycle)
            rejected = run(SPX, "graph", source, success=False)
            self.assertIn(b"SPX-H006", rejected.stderr)

            # A callable that is no static alias is captured with its environment.
            mutable = SOURCE.replace("let op = inc;", "let mut op = inc;")
            indirect = """module compose;
@id("compose.apply") fn apply(op:fn(i64)->i64)->i64 {
    let offset = 2;
    let composed = fn(x:i64)->i64 { op(x) + offset };
    composed(1)
}
@id("compose.inc") fn inc(x:i64)->i64 { x + 1 }
@id("compose.main") fn main()->i64 { apply(inc) }
"""
            # A returned closure owns a copy of the callable of its creator.
            returned = (
                escaped.replace("make(k:i64)", "make(k:i64, op:fn(i64)->i64)")
                .replace("let op = inc;", "")
                .replace("make(2)", "make(2, inc)")
            )
            for captured, expected in ((mutable, 48), (indirect, 4), (returned, 46)):
                source.write_text(captured)
                run(SPX, "check", source)
                for args in [(SPX, "run", source), (SPX, "run", source, "--native")]:
                    self.assertEqual(run(*args).stdout, f"{expected}\n".encode())
            rebound = SOURCE.replace("offset = 99;", "offset = 99; let op = dec;")
            source.write_text(rebound)
            out = run(SPX, "check", source, success=False)
            # A second declaration of the name stays an error.
            self.assertIn(b"SPX-T209", out.stderr)
            source.write_text(SOURCE.replace("offset = 99;", "op = dec;"))
            assigned = run(SPX, "check", source, success=False)
            self.assertIn(b"SPX-U101", assigned.stderr)
            # Removing the selected target cannot leave a graph with a stale edge.
            source.write_text(SOURCE.replace("let op = inc;", "let op = removed;"))
            stale = run(SPX, "graph", source, success=False)
            self.assertIn(b"SPX-T202", stale.stderr)
            self.assertEqual(stale.stdout, b"")


if __name__ == "__main__":
    unittest.main()
