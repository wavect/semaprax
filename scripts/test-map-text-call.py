#!/usr/bin/env python3
"""Opt-in string-key map direct-call backend and postcondition regression."""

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
SOURCE = """module map_text;
@id("map_text.lookup") fn lookup(counts: borrow Map<string, i64>, key: string) -> i64
    requires map_len(counts) <= 2usize
    ensures result == map_get_or(counts, key, 0)
{
    map_get_or(counts, key, 0)
}
@id("map_text.main") fn main() -> i64 {
    let mut m = map_new(1usize);
    m = map_set(m, "é", 7);
    lookup(m, "é")
}
"""
WASM = """import {readFile} from 'node:fs/promises';
import {instantiateBytes} from './semaprax.js';
const {instance} = await instantiateBytes(await readFile('./app.wasm'));
for (let i=0; i<3; i++) {
  const value = instance.exports.semaprax_main();
  if (value !== 7n) throw Error(`wrong result: ${value}`);
}
console.log('7');
"""


@unittest.skipUnless(
    all(p and Path(p).is_absolute() for p in (SPX, TMPDIR, NODE)),
    "absolute SPX, TMPDIR and Node required",
)
class MapTextCall(unittest.TestCase):
    def test_borrowed_map_contract_across_engines(self):
        with tempfile.TemporaryDirectory(prefix="map-text-call-", dir=TMPDIR) as work:
            root = Path(work).resolve()
            source = root / "input.spx"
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

            run(SPX, "fmt", source)
            canonical = source.read_text()
            run(SPX, "check", source)
            trace_args = (source, "--function", "map_text.main", "--contract-trace")
            legacy = run(SPX, "interpret", *trace_args, success=False)
            self.assertIn(b"SPX-F102", legacy.stderr)
            ok = json.loads(run(SPX, "interpret-strings", *trace_args).stdout)
            self.assertEqual(
                ok["schema"], "semaprax.contract-trace.internal-strings.v1"
            )
            self.assertEqual(ok["outcome"], {"kind": "returned", "value": 7})
            self.assertEqual(ok["dropped"], 0)
            self.assertEqual(run(SPX, "run", source, "--native").stdout, b"7\n")
            site = root / "web"
            run(SPX, "build", source, "--target", "web", "-o", site)
            (site / "probe.mjs").write_text(WASM)
            result = subprocess.run(
                [NODE, "probe.mjs"], cwd=site, capture_output=True, timeout=120
            )
            self.assertEqual(result.returncode, 0, (result.stdout, result.stderr))
            self.assertEqual(result.stdout, b"7\n")

            wrong = canonical.replace(
                "{\n    map_get_or(counts, key, 0)\n}", "{\n    0\n}", 1
            )
            self.assertNotEqual(wrong, canonical)
            source.write_text(wrong)
            trace = run(SPX, "interpret-strings", *trace_args, success=False)
            self.assertEqual(trace.returncode, 1, trace.stderr)
            report = json.loads(trace.stdout)
            self.assertEqual(
                report["schema"], "semaprax.contract-trace.internal-strings.v1"
            )
            self.assertEqual(report["outcome"]["kind"], "failed")
            status = report["outcome"]["status"]
            self.assertEqual(status["domain_id"], "semaprax.contract.v1")
            self.assertEqual(status["code"], 2)
            self.assertTrue(
                any(
                    event["function"] == "map_text.lookup"
                    and event["phase"] == "ensures"
                    and event["outcome"] == "failed"
                    for event in report["events"]
                )
            )


if __name__ == "__main__":
    unittest.main()
