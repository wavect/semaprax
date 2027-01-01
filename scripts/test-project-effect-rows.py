#!/usr/bin/env python3
"""Opt-in cross-module callback-effect and authority regression."""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest

SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")

MANIFEST = """schema = "semaprax.manifest.v1"

[package]
name = "effectrows"
version = "0.1.0"

[modules]
entry = "example.app"
sources = ["src/app.spx", "src/helper.spx", "src/tests.spx"]
tests = ["example.tests"]

[exports]
web = ["example.main"]
"""
HELPER = """module example.helper;
@id("example.apply")
fn apply(f: fn(i64) -> i64, x: i64) -> i64
    uses { callback.f }
{ f(x) }
"""
APP = """module example.app;
use function @id("example.apply") from example.helper as apply;
permit { process.args.read, process.stderr.write, process.stdout.write }
@id("example.pure") fn pure(x: i64) -> i64 { x }
@id("example.out") fn emit(x: i64) -> i64 uses { process.stdout.write } { println("out"); x }
@id("example.err") fn warn(x: i64) -> i64 uses { process.stderr.write } { eprintln("err"); x }
@id("example.args") fn count(x: i64) -> i64 uses { process.args.read } { let n = args_len(); x }
@id("example.main") fn main() -> i64
    uses { process.args.read, process.stderr.write, process.stdout.write }
{
    let log = emit;
    let a = apply(pure, 1);
    let b = apply(log, a);
    let c = apply(warn, b);
    let d = apply(count, c);
    0
}
"""
TESTS = """module example.tests;
@id("example.tests.main") fn main() -> i64 { 0 }
"""


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and TMPDIR and Path(TMPDIR).is_absolute(),
    "absolute SPX and TMPDIR required",
)
class ProjectEffectRows(unittest.TestCase):
    def command(self, root, *args):
        return subprocess.run([SPX, *args], cwd=root, capture_output=True, timeout=120)

    def test_cross_module_alias_and_authority(self):
        with tempfile.TemporaryDirectory(
            prefix="project-effect-rows-", dir=TMPDIR
        ) as tmp:
            root = Path(tmp).resolve()
            (root / "src").mkdir()
            for name, data in (
                ("semaprax.toml", MANIFEST),
                ("src/app.spx", APP),
                ("src/helper.spx", HELPER),
                ("src/tests.spx", TESTS),
            ):
                (root / name).write_text(data)

            def canonical():
                result = self.command(root, "fmt", ".")
                self.assertEqual(result.returncode, 0, (result.stdout, result.stderr))

            canonical()
            for args in (("check", "."), ("run", "."), ("run", ".", "--native")):
                result = self.command(root, *args)
                self.assertEqual(
                    result.returncode, 0, (args, result.stdout, result.stderr)
                )
                if args[0] == "run":
                    self.assertEqual(result.stdout, b"out\n")
                    self.assertEqual(result.stderr, b"err\n")
            app = root / "src/app.spx"
            app.write_text(
                APP.replace(
                    "uses { process.args.read, process.stderr.write, process.stdout.write }\n{",
                    "uses { process.args.read, process.stderr.write }\n{",
                    1,
                )
            )
            canonical()
            denied = self.command(root, "check", ".")
            self.assertNotEqual(denied.returncode, 0)
            self.assertEqual(denied.stdout, b"")
            self.assertIn(b"SPX-E102", denied.stderr)
            self.assertIn(b"process.stdout.write", denied.stderr)
            app.write_text(
                APP.replace(
                    "permit { process.args.read, process.stderr.write, process.stdout.write }",
                    "permit { process.stderr.write, process.stdout.write }",
                )
            )
            canonical()
            denied = self.command(root, "check", ".")
            self.assertNotEqual(denied.returncode, 0)
            self.assertEqual(denied.stdout, b"")
            self.assertIn(b"SPX-G172", denied.stderr)
            self.assertIn(b"process.args.read", denied.stderr)


if __name__ == "__main__":
    unittest.main()
