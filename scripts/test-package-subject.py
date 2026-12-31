#!/usr/bin/env python3
"""Live public CLI regression for exported generic dependency subjects.

Set SPX to an absolute compiler path and TMPDIR to private scratch.
The fixture uses no registry, network, or preexisting cache.
"""

import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

SPX = os.environ.get("SPX")
TMPDIR = os.environ.get("TMPDIR")
NODE = shutil.which("node")
PROVIDER = """module acme.generic;
@id("acme.generic.identity")
fn identity<T>(value: T) -> T { value }
@id("acme.generic.main")
fn main() -> i64 { 0 }
"""
API = """module consumer.api;
use function @id("acme.generic.identity") from acme.generic as identity;
@id("consumer.answer")
fn answer() -> i64 {
    let number = identity<i64>(41);
    let enabled = identity<bool>(true);
    if enabled { number + 1 } else { 0 }
}
"""
CONSUMER = """module consumer.app;
use function @id("consumer.answer") from consumer.api as answer;
@id("consumer.main")
fn main() -> i64 { answer() }
"""
TESTS = """module consumer.tests;
@id("consumer.tests.main")
fn main() -> i64 { 0 }
"""
MANIFEST = """schema = "semaprax.manifest.v1"

[package]
name = "consumer"
version = "0.1.0"

[modules]
entry = "consumer.app"
sources = ["src/api.spx", "src/app.spx", "src/tests.spx"]
tests = ["consumer.tests"]

[exports]
web = ["consumer.answer"]

[dependencies]
acme.generic = "^1.0.0"

[dependency-sources]
acme.generic = "vendor/acme-generic.subject.json"
"""


def fixture(root, compiler):
    """Create a local provider subject and checked consumer; return CLI runner."""
    (root / "src").mkdir()
    (root / "vendor").mkdir()
    provider = root / "provider.spx"
    provider.write_text(PROVIDER)
    (root / "src/api.spx").write_text(API)
    (root / "src/app.spx").write_text(CONSUMER)
    (root / "src/tests.spx").write_text(TESTS)
    (root / "semaprax.toml").write_text(MANIFEST)

    def run(*args, reject=None, code=1):
        proc = subprocess.run(
            [compiler, *map(str, args)], cwd=root, capture_output=True, timeout=120
        )
        if reject is not None:
            if (
                proc.returncode != code
                or proc.stdout
                or reject.encode() not in proc.stderr
            ):
                raise AssertionError(
                    (args, proc.returncode, proc.stderr[:800], proc.stdout[:300])
                )
            return None
        if proc.returncode != 0:
            raise AssertionError((args, proc.stderr.decode(errors="replace")))
        return proc.stdout

    run("fmt", provider)
    subject = run("package", "subject", provider, "--version", "1.0.0")
    if json.loads(subject)["schema"] != "semaprax.offline-semantic-package-subject.v3":
        raise AssertionError("expected Subject-v3")
    (root / "vendor/acme-generic.subject.json").write_bytes(subject)
    run("fmt", ".")
    run("fmt", ".", "--check")
    run("check", "semaprax.toml")
    return run


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and TMPDIR and Path(TMPDIR).is_absolute() and NODE,
    "absolute SPX and TMPDIR plus Node required",
)
class GenericPackageSubject(unittest.TestCase):
    def test_generic_subject_replays_and_runs_through_all_engines(self):
        with tempfile.TemporaryDirectory(prefix="generic-subject-", dir=TMPDIR) as work:
            root = Path(work).resolve()
            run = fixture(root, SPX)
            run("lock", "semaprax.toml", "--write")
            lock = (root / "semaprax.lock").read_bytes()
            run("lock", "semaprax.toml", "--verify")
            graph = json.loads(run("graph", "semaprax.toml"))
            self.assertEqual(
                graph["generic_imports"]["declarations"], ["acme.generic.identity"]
            )
            self.assertEqual(graph["generic_imports"]["authority"], "none")
            self.assertEqual(run("run", "semaprax.toml"), b"42\n")
            self.assertEqual(run("run", "semaprax.toml", "--native"), b"42\n")
            run("build", "semaprax.toml", "--target", "web", "-o", "web")
            descriptor = json.loads(
                (root / "web/semaprax.scalar-exports.json").read_bytes()
            )
            functions = descriptor["scalar_abi"]["functions"]
            self.assertEqual([f["stable_id"] for f in functions], ["consumer.answer"])
            self.assertEqual(functions[0]["parameters"], [])
            self.assertEqual(functions[0]["result"], "i64")
            js = """import { readFileSync } from "node:fs";
import { instantiateBytes } from "./web/semaprax.bindings.js";
const api = await instantiateBytes(readFileSync("web/app.wasm"));
const result = api.call("consumer.answer");
if (!result.ok || result.value !== 42n) throw Error("wrong Wasm result");
console.log(String(result.value));
"""
            (root / "probe.mjs").write_text(js)
            result = subprocess.run(
                [NODE, "probe.mjs"], cwd=root, capture_output=True, timeout=60
            )
            self.assertEqual(
                result.returncode, 0, result.stderr.decode(errors="replace")
            )
            self.assertEqual(result.stdout, b"42\n")
            run("lock", "semaprax.toml", "--verify")
            self.assertEqual((root / "semaprax.lock").read_bytes(), lock)

    def test_exact_instance_selection_and_held_subject(self):
        with tempfile.TemporaryDirectory(prefix="generic-import-", dir=TMPDIR) as work:
            root = Path(work).resolve()
            run = fixture(root, SPX)
            subject = root / "vendor/acme-generic.subject.json"
            original = subject.read_bytes()
            create = ("package", "subject", "provider.spx", "--version")
            self.assertEqual(run(*create, "1.0.0"), original)
            self.assertTrue(original.endswith(b"}"))
            self.assertEqual(json.loads(original)["payload"]["capabilities"], [])
            run(*create, "one", reject="SPX-PL604")
            run(*create, "1.0.0", "extra", reject="usage:", code=2)
            run("fetch", "cache", subject)
            manifest = "semaprax.toml"
            run("lock", manifest, "--write")
            lock = (root / "semaprax.lock").read_bytes()
            template = "acme.generic.identity"

            def instance(ty):
                return f"semaprax.function-instance.v1:{len(template)}:{template}:1:{len(ty)}:{ty}"

            listing = ("package", "instances", manifest, template)
            full = json.loads(run(*listing, "--require", instance("i64")))
            self.assertEqual(full["schema"], "semaprax.image-function-instances.v1")
            self.assertEqual(full["template_id"], template)
            self.assertEqual(full["module"], "acme.generic")
            self.assertEqual(full["total_instances"], 2)
            self.assertFalse(full["source_authority"])
            self.assertFalse(full["target_execution"])
            self.assertEqual(
                full["project_revision"],
                json.loads(run("graph", manifest))["project_revision"],
            )
            digest = json.loads(original)["digest"].removeprefix("sha256:")
            self.assertEqual(
                full["path"], f"dependencies/{digest[:32]}/{digest[32:]}.spx"
            )
            self.assertEqual(
                {row["instance_id"] for row in full["instances"]},
                {instance("i64"), instance("bool")},
            )
            page = (*listing, "--page-size", "1")
            first = json.loads(run(*page, "--require", instance("bool")))
            cursor = first["next_cursor"]
            second = json.loads(run(*page, "--cursor", cursor))
            self.assertIsNone(second["next_cursor"])
            self.assertEqual(
                first["instances"] + second["instances"], full["instances"]
            )
            run(*listing, "--require", instance("u8"), reject="SPX-G227")
            run(*listing[:-1], "absent.template", reject="SPX-G227")
            run(*listing, "--page-size", "0", reject="SPX-G228")
            run(*listing, "--cursor", cursor, reject="SPX-G229")
            run(
                *listing,
                "--require",
                instance("bool"),
                "--require",
                instance("i64"),
                reject="usage:",
                code=2,
            )

            # A different valid provider version invalidates the old lock and cursor.
            subject.write_bytes(run(*create, "1.0.1"))
            run("lock", manifest, "--verify", reject="SPX-J123")
            run(*page, "--cursor", cursor, reject="SPX-G229")
            subject.write_bytes(run(*create, "2.0.0"))
            run("check", manifest, reject="SPX-J123")
            subject.write_bytes(
                original.replace(b"acme.generic.identity", b"acme.generic.modified")
            )
            run("check", manifest, reject="SPX-J123")
            subject.write_bytes(original)
            run("lock", manifest, "--verify")
            self.assertEqual((root / "semaprax.lock").read_bytes(), lock)

            tests = root / "src/tests.spx"
            tests.write_text(
                TESTS.replace(
                    "module consumer.tests;",
                    'module consumer.tests;\nuse function @id("acme.generic.identity") from acme.generic as identity;',
                ).replace("{ 0 }", "{ if identity<u8>(7u8) == 7u8 { 0 } else { 1 } }")
            )
            run("fmt", tests)
            with_test = json.loads(run(*listing))
            self.assertIn(
                instance("u8"), [r["instance_id"] for r in with_test["instances"]]
            )
            run(*listing, "--require", instance("u8"), reject="SPX-G227")
            (root / "provider.spx").write_text(
                PROVIDER.replace(
                    "value: T) -> T { value }",
                    "value: own Box<T>) -> T { box_into_inner<T>(value) }",
                )
            )
            subject.write_bytes(run(*create, "1.0.0"))
            run(*listing, reject="SPX-G172")
            (root / "provider.spx").write_text(PROVIDER.replace("{ value }", "{"))
            run(*create, "1.0.0", reject="SPX-P")


if __name__ == "__main__":
    unittest.main()
