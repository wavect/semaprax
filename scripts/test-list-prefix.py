#!/usr/bin/env python3
"""Opt-in bundled prefix callbacks across interpreter, native and WebAssembly."""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")
NODE = os.environ.get("NODE") or shutil.which("node") or ""
HERE = Path(__file__).resolve().parent.parent
MANIFEST = (
    HERE / "benchmarks/cross-language-v1/ailang/pipeline/bundled/semaprax.toml"
).read_text()
TESTS = 'module consumer.tests; @id("consumer.tests.main") fn main()->i64 { 0 }\n'
PREFIX = """module consumer.app;
use function @id("std.list.take_map") from std.list as take_map;
use function @id("std.list.take_while") from std.list as take_while;
@id("consumer.plus") fn plus(x:i64)->i64 { x + 10 }
@id("consumer.stop") fn stop(x:i64)->bool {
    if x == 3 { false } else if x == 4 { 42 / (x - 4) == 0 } else { true }
}
@id("consumer.map_fault") fn map_fault(x:i64)->i64 {
    if x == 3 { 9223372036854775807 + x } else if x == 4 { 42 / (x - 4) } else { x + 10 }
}
@id("consumer.pred_fault") fn pred_fault(x:i64)->bool {
    if x == 3 { 9223372036854775807 + x > 0 } else if x == 4 { 42 / (x - 4) == 0 } else { true }
}
@id("consumer.main") fn main()->i64 {
"""
SUCCESS = """    let input = vec_of<i64>(1, 2, 3, 4);
    let empty: Vec<i64> = [];
    let none = take_map(input, 0usize, map_fault);
    let first = take_map(input, 2usize, map_fault);
    let all = take_map(input, 99usize, plus);
    let no_items = take_map(empty, 99usize, map_fault);
    let kept = take_while(input, stop);
    let no_kept = take_while(empty, pred_fault);
    if vec_len<i64>(none) == 0usize && vec_len<i64>(first) == 2usize
        && vec_get<i64>(first, 0usize) == 11 && vec_get<i64>(first, 1usize) == 12
        && vec_len<i64>(all) == 4usize && vec_get<i64>(all, 0usize) == 11
        && vec_get<i64>(all, 3usize) == 14 && vec_len<i64>(no_items) == 0usize
        && vec_len<i64>(kept) == 2usize && vec_get<i64>(kept, 0usize) == 1
        && vec_get<i64>(kept, 1usize) == 2 && vec_len<i64>(no_kept) == 0usize
        && vec_len<i64>(input) == 4usize && vec_get<i64>(input, 2usize) == 3
        && vec_get<i64>(input, 3usize) == 4
    { 42 } else { -1 }
}
"""
FAIL_MAP = """    let input = vec_of<i64>(1, 2, 3, 4);
    let out = take_map(input, 4usize, map_fault);
    i64_from_usize(vec_len<i64>(out))
}
"""
FAIL_WHILE = """    let input = vec_of<i64>(1, 2, 3, 4);
    let out = take_while(input, pred_fault);
    i64_from_usize(vec_len<i64>(out))
}
"""
WASM = """import { readFileSync } from "node:fs";
import { instantiateBytes, semanticStatus } from "./site/semaprax.js";
const { instance } = await instantiateBytes(readFileSync("site/app.wasm"));
for (let i = 0; i < 2; i++) {
  try { console.log(String(instance.exports.semaprax_main())); }
  catch (error) {
    const status = semanticStatus(error);
    if (!status || status.domain_id !== "semaprax.arithmetic.v1" || status.code !== 1) throw error;
    console.log("addition overflow");
  }
}
"""


@unittest.skipUnless(
    all(p and Path(p).is_absolute() for p in (SPX, TMPDIR, NODE)),
    "absolute SPX, TMPDIR and Node required",
)
class ListPrefix(unittest.TestCase):
    def test_prefix_order_ownership_and_failure_across_engines(self):
        for name, body, failure in (
            ("success", SUCCESS, False),
            ("map-failure", FAIL_MAP, True),
            ("while-failure", FAIL_WHILE, True),
        ):
            with (
                self.subTest(case=name),
                tempfile.TemporaryDirectory(prefix="list-prefix-", dir=TMPDIR) as work,
            ):
                root = Path(work).resolve()
                (root / "src").mkdir()
                (root / "semaprax.toml").write_text(MANIFEST)
                (root / "src/app.spx").write_text(PREFIX + body)
                (root / "src/tests.spx").write_text(TESTS)

                def run(*args, fail=False):
                    out = subprocess.run(
                        list(map(str, args)), cwd=root, capture_output=True, timeout=120
                    )
                    if fail:
                        self.assertEqual(
                            out.returncode, 1, (args, out.stdout, out.stderr)
                        )
                        self.assertEqual(out.stdout, b"")
                        self.assertIn(b"addition overflow", out.stderr)
                        self.assertNotIn(b"division by zero", out.stderr)
                    else:
                        self.assertEqual(
                            out.returncode, 0, (args, out.stdout, out.stderr)
                        )
                    return out.stdout

                run(SPX, "fmt", ".")
                run(SPX, "check", ".")
                for flags in ([], ["--native"]):
                    observed = run(SPX, "run", ".", *flags, fail=failure)
                    if not failure:
                        self.assertEqual(observed, b"42\n")
                run(SPX, "build", ".", "--target", "web", "-o", "site")
                (root / "probe.mjs").write_text(WASM)
                self.assertEqual(
                    run(NODE, "probe.mjs"),
                    (b"addition overflow\n" if failure else b"42\n") * 2,
                )


if __name__ == "__main__":
    unittest.main()
