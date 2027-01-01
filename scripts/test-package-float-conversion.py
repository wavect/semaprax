#!/usr/bin/env python3
"""Opt-in package scalar-export conversion parity across all three engines."""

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
MANIFEST = """schema = "semaprax.manifest.v1"

[package]
name = "consumer"
version = "0.1.0"

[modules]
entry = "consumer.app"
sources = ["src/app.spx", "src/tests.spx"]
tests = ["consumer.tests"]

[exports]
web = ["consumer.convert"]
"""
APP = """module consumer.app;
@id("consumer.convert") fn convert(x: i64) -> i64 {
    let value = f64_from_i64(x);
    if (x == -1 && value == -1.0)
        || (x == 9007199254740993 && value == 9007199254740992.0)
        || (x == 9007199254740995 && value == 9007199254740996.0)
        || (x == -9007199254740993 && value == -9007199254740992.0)
        || (x == -9223372036854775807 - 1 && value == -9223372036854775808.0)
        || (x == 9223372036854775807 && value == 9223372036854775808.0)
        || (x == 0 && value == 0.0)
    { 1 } else { 0 }
}
@id("consumer.main") fn main() -> i64 {
    if convert(-1) == 1 && convert(9007199254740993) == 1
        && convert(9007199254740995) == 1 && convert(-9007199254740993) == 1
        && convert(-9223372036854775807 - 1) == 1
        && convert(9223372036854775807) == 1 && convert(0) == 1
    { 42 } else { 0 }
}
"""
TESTS = """module consumer.tests;
use function @id("consumer.convert") from consumer.app as convert;
@id("consumer.tests.main") fn main() -> i64 {
    if convert(9007199254740993) == 1 && convert(-1) == 1 { 0 } else { 1 }
}
"""
PROBE = """import { readFileSync } from "node:fs";
import { instantiateBytes } from "./site/semaprax.bindings.js";
const api = await instantiateBytes(readFileSync("site/app.wasm"));
for (let repeat = 0; repeat < 3; repeat++) {
  for (const x of [-1n, 0n, 9007199254740993n, 9007199254740995n,
                   -9007199254740993n, -9223372036854775808n, 9223372036854775807n]) {
    const result = api.call("consumer.convert", x);
    if (!result.ok || result.value !== 1n) throw Error(`wrong result for ${x}`);
  }
}
console.log("ok");
"""


@unittest.skipUnless(
    all(p and Path(p).is_absolute() for p in (SPX, TMPDIR, NODE)),
    "absolute SPX, TMPDIR and Node required",
)
class PackageFloatConversion(unittest.TestCase):
    def test_public_scalar_conversion_and_neighbor_refusal(self):
        with tempfile.TemporaryDirectory(
            prefix="package-conversion-", dir=TMPDIR
        ) as work:
            root = Path(work).resolve()
            (root / "src").mkdir()
            (root / "semaprax.toml").write_text(MANIFEST)
            app = root / "src/app.spx"
            app.write_text(APP)
            (root / "src/tests.spx").write_text(TESTS)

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

            run(SPX, "fmt", ".")
            canonical = app.read_text()
            run(SPX, "check", ".")
            self.assertEqual(
                b"tests passed (1 on declared inputs)\n", run(SPX, "test", ".").stdout
            )
            self.assertEqual(run(SPX, "run", ".").stdout, b"42\n")
            self.assertEqual(run(SPX, "run", ".", "--native").stdout, b"42\n")
            run(SPX, "build", ".", "--target", "web", "-o", "site")
            descriptor = json.loads(
                (root / "site/semaprax.scalar-exports.json").read_bytes()
            )
            self.assertEqual(
                [x["stable_id"] for x in descriptor["scalar_abi"]["functions"]],
                ["consumer.convert"],
            )
            (root / "probe.mjs").write_text(PROBE)
            self.assertEqual(run(NODE, "probe.mjs").stdout, b"ok\n")

            # The direct selector shares the package's scalar profile.
            direct = root / "direct.spx"
            direct.write_text(APP)

            def export(output, success=True):
                return run(
                    SPX,
                    "build",
                    direct,
                    "--target",
                    "web",
                    "--export",
                    "consumer.convert",
                    "-o",
                    output,
                    success=success,
                )

            export("direct-site")
            for number, statement in enumerate(
                [
                    "let values = vec_of<i64>(x); let item = vec_get<i64>(values, 0usize);",
                    "let boxed = box_new<i64>(x); let item = box_get<i64>(boxed);",
                    "let bytes = bytes_zeroed(3usize); let size = byte_len(bytes_as_slice(bytes));",
                    'let text = "abc"; let item = string_byte_at(text, 0);',
                ]
            ):
                direct.write_text(
                    APP.replace("let value =", statement + " let value =")
                )
                run(SPX, "check", direct)
                output = f"unrelated-{number}"
                denied = export(output, success=False)
                self.assertIn(b"SPX-W115", denied.stderr)
                self.assertFalse((root / output).exists())

            # Keep the checked inverse in the public export, not an unreachable helper.
            self.assertIn("f64_from_i64(x)", canonical)
            app.write_text(
                canonical.replace("f64_from_i64(x)", "f64_from_i64(i64_from_f64(1.0))")
            )
            refused = run(
                SPX, "build", ".", "--target", "web", "-o", "denied", success=False
            )
            self.assertFalse((root / "denied").exists())
            self.assertIn(b"i64_from_f64", refused.stderr)
            self.assertIn(b"SPX-W116", refused.stderr)


if __name__ == "__main__":
    unittest.main()
