"""One private application runs all callback failure probes on each backend."""

import os
import runpy
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parent
SPX = Path(os.environ["SPX"]).resolve()
# A correct traversal fails at key 2 after visiting key 1. Starting with
# the first inserted key (3) would overflow, a different arithmetic status.
PROBES = """
@id("ordered.app.trip")
fn trip(key: i64, value: i64) -> i64 {
    if key == 3 { 9223372036854775807 + key } else { value / (key - 2) }
}
@id("ordered.app.reject")
fn reject(key: i64, value: i64) -> bool { trip(key, value) < 0 }

@id("ordered.app.main")
fn main() -> i64
    uses { process.args.read }
{
    let mode = args_len();
    if mode == 0usize { return cases(); }
    let keys = vec_of<i64>(3, 1, 2, 1);
    let values = vec_of<i64>(3, 4, 5, 0);
    if mode == 1usize {
        let failed = build(keys, values, 3usize, explode);
        failed.status
    } else {
        let built = build(keys, values, 3usize, append);
        if mode == 2usize {
            let mapped = transform(built.values, trip);
            mapped.status
        } else {
            let selected = filter(built.values, reject);
            selected.status
        }
    }
}
"""
WEB = """
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { instantiateBytes, semanticStatus } from './semaprax.js';
const bytes = readFileSync('app.wasm');
for (let mode = 0; mode < 4; ++mode) {
  const {instance} = await instantiateBytes(bytes, {args: Array(mode).fill('x')});
  for (let pass = 0; pass < 4; ++pass) {
    const run = () => instance.exports.semaprax_main();
    if (!mode) assert.equal(run(), 0n);
    else assert.throws(run, error => {
      const status = semanticStatus(error);
      return status?.domain_id === 'semaprax.arithmetic.v1' && status.code === 4;
    });
  }
}
"""


def run(*args, cwd=None, status=0):
    p = subprocess.run(args, cwd=cwd, capture_output=True, timeout=100, text=True)
    assert p.returncode == status, (args, p.returncode, p.stdout, p.stderr)
    return p


def check(work):
    runpy.run_path(str(ROOT / "reference.py"))["run"]()
    run(SPX, "fmt", ROOT, "--check")
    run(SPX, "test", ROOT)
    app = work / "app"
    shutil.copytree(ROOT / "src", app / "src")
    shutil.copy(ROOT / "semaprax.toml", app)
    source = app / "src/app.spx"
    text = source.read_text().replace('@id("ordered.app.main")\nfn main()', '@id("ordered.app.cases")\nfn cases()')
    source.write_text(text.replace('@id("ordered.app.append")', 'permit { process.args.read }\n@id("ordered.app.append")') + PROBES)
    tests = app / "src/tests.spx"
    tests.write_text(tests.read_text().replace("ordered.app.main", "ordered.app.cases"))
    run(SPX, "fmt", app)
    native = work / "native"
    for engine in ("interpreter", "native"):
        if engine == "native":
            run(SPX, "build", app, "--target", "native", "-o", native)
        command = [native] if engine == "native" else [SPX, "run", app, "--"]
        assert run(*command).stdout == ""
        for mode in (1, 2, 3):
            failure = run(*command, *(["x"] * mode), status=1)
            assert not failure.stdout and "arithmetic" in failure.stderr.lower(), failure
            # Overflow would mean that key 3 ran before key 2.
            expected = "invalid division" if engine == "native" else "\"domain_id\":\"semaprax.arithmetic.v1\",\"code\":4"
            assert expected in failure.stderr, failure
        print(engine, "passed")
    site = work / "web"
    run(SPX, "build", app, "--target", "web", "-o", site)
    (site / "probe.mjs").write_text(WEB)
    run("node", "probe.mjs", cwd=site)
    print("WebAssembly passed")


if __name__ == "__main__":
    with TemporaryDirectory() as folder:
        check(Path(folder))
