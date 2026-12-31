#!/usr/bin/env python3
"""Opt-in interpreter, native and Core Wasm bundled list operation regression."""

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
APP = """module consumer.app;
use function @id("std.list.take") from std.list as take;
use function @id("std.list.drop") from std.list as drop_items;
use function @id("std.list.contains") from std.list as contains;
use function @id("std.list.get_or") from std.list as get_or;
@id("consumer.main") fn main()->i64 {
    let input = vec_of<i64>(5, 2, 5, 9);
    let empty = vec_with_capacity<i64>(0usize);
    let none = take(input, 0usize);
    let all = take(input, 99usize);
    let prefix = take(input, 3usize);
    let suffix = drop_items(input, 1usize);
    let whole = drop_items(input, 0usize);
    let beyond = drop_items(input, 99usize);
    let empty_take = take(empty, 99usize);
    let empty_drop = drop_items(empty, 99usize);
    let composed = drop_items(prefix, 1usize);
    if vec_len<i64>(none) == 0usize && vec_len<i64>(all) == 4usize
        && vec_len<i64>(suffix) == 3usize && vec_len<i64>(whole) == 4usize
        && vec_len<i64>(beyond) == 0usize && vec_len<i64>(empty_take) == 0usize
        && vec_len<i64>(empty_drop) == 0usize && vec_len<i64>(composed) == 2usize
        && get_or(input, 0usize, -1) == 5 && get_or(input, 3usize, -1) == 9
        && get_or(input, 4usize, -1) == -1 && get_or(empty, 0usize, -7) == -7
        && get_or(all, 2usize, -1) == 5 && get_or(suffix, 0usize, -1) == 2
        && get_or(composed, 0usize, -1) == 2 && get_or(composed, 1usize, -1) == 5
        && contains(input, 5) && contains(input, 9) && !contains(input, 7)
        && !contains(empty, 5) && get_or(input, 2usize, -1) == 5
    { 42 } else { -1 }
}
"""
TESTS = """module consumer.tests;
@id("consumer.tests.main") fn main()->i64 { 0 }
"""
WASM = """import { readFileSync } from "node:fs";
import { instantiateBytes } from "./site/semaprax.js";
const { instance } = await instantiateBytes(readFileSync("site/app.wasm"));
console.log(String(instance.exports.semaprax_main()));
"""


@unittest.skipUnless(
    all(p and Path(p).is_absolute() for p in (SPX, TMPDIR, NODE)),
    "absolute SPX, TMPDIR and Node required",
)
class ListOperations(unittest.TestCase):
    def test_borrowed_list_operations_across_engines(self):
        with tempfile.TemporaryDirectory(prefix="list-operations-", dir=TMPDIR) as work:
            root = Path(work).resolve()
            (root / "src").mkdir()
            (root / "semaprax.toml").write_text(MANIFEST)
            (root / "src/app.spx").write_text(APP)
            (root / "src/tests.spx").write_text(TESTS)

            def run(*args):
                out = subprocess.run(
                    list(map(str, args)), cwd=root, capture_output=True, timeout=120
                )
                self.assertEqual(out.returncode, 0, (args, out.stdout, out.stderr))
                return out.stdout

            run(SPX, "fmt", ".")
            run(SPX, "check", ".")
            self.assertEqual(run(SPX, "run", "."), b"42\n")
            self.assertEqual(run(SPX, "run", ".", "--native"), b"42\n")
            run(SPX, "build", ".", "--target", "web", "-o", "site")
            (root / "probe.mjs").write_text(WASM)
            self.assertEqual(run(NODE, "probe.mjs"), b"42\n")


if __name__ == "__main__":
    unittest.main()
