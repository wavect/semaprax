#!/usr/bin/env python3
"""Publish two libraries over one shared package, then use both offline.

Set SPX to an absolute compiler path and TMPDIR to absolute private scratch.
Python 3.11 or later is required. Every package, lock and catalog comes from
the public commands. Credentials are random and grant nothing outside scratch.
No network, signature or hosted service is involved.
"""

import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest

SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")
SCRIPT = Path(__file__).resolve().with_name("package-publish.py")
DIGEST = re.compile(r"sha256:[0-9a-f]{64}")

BASE = """module base;
@id("base.value") fn value() -> i64 { 40 }
@id("base.test_value") fn test_value() -> i64 { if value() == 40 { 0 } else { 1 } }
@id("base.main") fn main() -> i64 { 0 }
"""
LIBRARY = """module NAME;
use function @id("base.value") from base as base_value;
export v1 {
    function "NAME.value";
    effects {}
}
@id("NAME.value") fn value() -> i64 { base_value() + STEP }
@id("NAME.main") fn main() -> i64 { 0 }
"""
LIBRARY_TESTS = """module NAME.tests;
use function @id("NAME.value") from NAME as value;
@id("NAME.tests.main") fn main() -> i64 { 0 }
@id("NAME.tests.test_value") fn test_value() -> i64 { if value() == EXPECTED { 0 } else { 1 } }
"""
LIBRARY_MANIFEST = """schema = "semaprax.manifest.v1"

[package]
name = "NAME"
version = "1.0.0"
minimum-compiler = "0.14.0"

[modules]
entry = "NAME"
sources = ["src/NAME.spx", "src/tests.spx"]
tests = ["NAME.tests"]

[exports]
web = ["NAME.value"]

[dependencies]
base = "^1.0.0"
"""
APP_LEFT = """module consumer.app;
use function @id("left.value") from left as left_value;
@id("consumer.main") fn main() -> i64 { left_value() }
"""
APP_BOTH = """module consumer.app;
use function @id("left.value") from left as left_value;
use function @id("right.value") from right as right_value;
@id("consumer.main") fn main() -> i64 { left_value() + right_value() }
"""
APP_TESTS = """module consumer.tests;
@id("consumer.tests.main") fn main() -> i64 { 0 }
"""
APP_MANIFEST = """schema = "semaprax.manifest.v1"

[package]
name = "consumer"
version = "0.1.0"

[modules]
entry = "consumer.app"
sources = ["src/app.spx", "src/tests.spx"]
tests = ["consumer.tests"]

[exports]
web = ["consumer.main"]
"""


def inventory(root):
    """Every file except the publisher's empty advisory `lock` file."""
    return {
        str(path.relative_to(root)): path.read_bytes()
        for path in root.rglob("*")
        if path.is_file() and path.name != "lock"
    }


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and TMPDIR and Path(TMPDIR).is_absolute(),
    "absolute SPX and TMPDIR required",
)
class PackageProject(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory(prefix="package-project-", dir=TMPDIR)
        self.addCleanup(work.cleanup)
        root = Path(work.name).resolve()
        self.producer, self.consumer = root / "producer", root / "consumer"
        self.producer.mkdir(mode=0o700)
        self.consumer.mkdir(mode=0o700)
        self.store = self.producer / "store"
        self.token = self.producer / "author.token"
        self.token.write_bytes(secrets.token_bytes(32))
        self.token.chmod(0o600)
        granted = "sha256:" + hashlib.sha256(self.token.read_bytes()).hexdigest()
        grants = [f"--grant={name}={granted}" for name in ("base", "left", "right")]
        self.tool("init", *grants)

        source = self.producer / "base.spx"
        source.write_text(BASE)
        self.spx("fmt", source)
        self.publish_base("1.0.0")
        self.leaf = self.snapshot("leaf")

    def spx(self, *args, success=True):
        out = subprocess.run(
            [SPX, *map(str, args)], cwd=self.consumer, capture_output=True, timeout=300
        )
        self.assertEqual(out.returncode == 0, success, (args, out.stdout, out.stderr))
        return out

    def tool(self, verb, *args, refuse=None):
        out = subprocess.run(
            [sys.executable, "-IB", SCRIPT, verb, "--store", self.store, *args],
            cwd=self.producer,
            capture_output=True,
            timeout=600,
        )
        if refuse is None:
            self.assertEqual(out.returncode, 0, (verb, args, out.stdout, out.stderr))
            return json.loads(out.stdout)
        self.assertEqual(out.returncode, 1, (verb, args, out.stdout, out.stderr))
        self.assertEqual(out.stdout, b"")
        self.assertIn(b"refused:", out.stderr)
        self.assertIn(refuse.encode(), out.stderr)
        return None

    def publish_base(self, version):
        receipt = self.tool(
            "publish", "--compiler", SPX, "--token-file", self.token, "--package", "base",
            "--version", version, "--source", self.producer / "base.spx",
        )  # fmt: skip
        self.assertEqual(receipt["status"], "published")

    def publish_project(self, name, approve=None, **kw):
        return self.tool(
            "publish-project", "--compiler", SPX, "--token-file", self.token,
            "--package", name, "--version", "1.0.0", "--project", self.producer / name,
            *(("--approve", approve) if approve else ()), **kw,
        )  # fmt: skip

    def review(self, name):
        """Review without publishing and return the digest to approve."""
        held = inventory(self.store)
        receipt = self.publish_project(name)
        self.assertRegex(receipt["review"], DIGEST)
        self.assertEqual(receipt["minimum_compiler"], "0.14.0")
        self.assertEqual(
            receipt["dependencies"], [{"package": "base", "range": "^1.0.0"}]
        )
        self.assertEqual(receipt["inputs"][0]["version"], "1.0.0")
        self.assertEqual(receipt["capabilities"], [])
        self.assertEqual(
            receipt["targets"], {"native64": "available", "wasm32": "available"}
        )
        self.assertNotEqual(receipt.get("status"), "published")
        self.assertEqual(inventory(self.store), held)
        return receipt["review"]

    def publish_library(self, name, step):
        self.library(name, step)
        project = self.producer / name
        before = inventory(project)
        receipt = self.publish_project(name, approve=self.review(name))
        self.assertEqual(receipt["status"], "published")
        self.assertEqual(inventory(project), before)

    def snapshot(self, name, **kw):
        return self.tool(
            "snapshot", "--compiler", SPX, "--out", self.producer / name,
            "--issued", "1000", "--expires", "2000", **kw,
        )  # fmt: skip

    def write_project(self, root, manifest, sources):
        (root / "src").mkdir(parents=True)
        (root / "semaprax.toml").write_text(manifest)
        for name, text in sources.items():
            self.edit(root / "src" / name, text)

    def edit(self, path, text):
        path.write_text(text)
        self.spx("fmt", path)

    def select(self, verb, project, coordinate, out, catalog, pin, *more, success=True):
        return self.spx(
            "package", verb, project, coordinate, "--out", out,
            "--directory", catalog, "--pin", pin, "--at", "1500", *more, success=success,
        )  # fmt: skip

    def library(self, name, step):
        """Install the shared package into a new locked producer Project."""
        draft, project = self.producer / (name + "-draft"), self.producer / name

        def fill(text):
            text = text.replace("NAME", name).replace("STEP", str(step))
            return text.replace("EXPECTED", str(40 + step))

        self.write_project(
            draft,
            fill(LIBRARY_MANIFEST),
            {name + ".spx": fill(LIBRARY), "tests.spx": fill(LIBRARY_TESTS)},
        )
        self.select(
            "install",
            draft,
            "base@1.0.0",
            project,
            self.producer / "leaf",
            self.leaf["pin"],
        )
        self.spx("lock", project, "--verify")
        self.spx("test", project)

    def test_two_libraries_share_one_package_in_an_offline_consumer(self):
        self.publish_library("left", 1)
        self.publish_library("right", 2)
        # A newer shared release must not displace the one both libraries admit.
        self.publish_base("1.1.0")
        self.publish_base("2.0.0")
        receipt = self.snapshot("catalog")
        self.assertEqual(receipt["count"], 5)
        pin, catalog = receipt["pin"], self.consumer / "catalog"
        shutil.copytree(self.producer / "catalog", catalog)
        # From here the consumer has only the catalog and its pin.
        shutil.rmtree(self.producer)

        self.write_project(
            self.consumer / "app",
            APP_MANIFEST,
            {"app.spx": APP_LEFT, "tests.spx": APP_TESTS},
        )
        original = inventory(self.consumer / "app")
        self.select("install", "app", "left@1.0.0", "one", catalog, pin)
        self.spx("lock", "one", "--verify")
        self.assertEqual(self.spx("run", "one").stdout, b"41\n")
        installed = inventory(self.consumer / "one")

        update = ("update", "one", "right@1.0.0", "both", catalog, pin)
        plan = json.loads(self.select(*update).stdout)
        self.assertFalse(plan["published"])
        self.assertFalse((self.consumer / "both").exists())
        # The shared package appears once, selected only through the libraries.
        self.assertEqual(
            {
                row["name"]: (row["version"], row["range"], row["requires"])
                for row in plan["after"]
            },
            {
                "base": ("1.0.0", None, {}),
                "left": ("1.0.0", "=1.0.0", {"base": "^1.0.0"}),
                "right": ("1.0.0", "=1.0.0", {"base": "^1.0.0"}),
            },
        )
        self.assertEqual([row["capabilities"] for row in plan["after"]], [[], [], []])
        approved = json.loads(self.select(*update, "--approve", plan["review"]).stdout)
        self.assertEqual(approved, {**plan, "published": True})
        self.assertEqual(inventory(self.consumer / "app"), original)
        self.assertEqual(inventory(self.consumer / "one"), installed)

        self.edit(self.consumer / "both/src/app.spx", APP_BOTH)
        self.spx("lock", "both", "--write")
        self.spx("lock", "both", "--verify")
        self.assertEqual(self.spx("run", "both").stdout, b"83\n")
        complete = inventory(self.consumer / "both")

        # Both libraries require base ^1.0.0, so a direct 2.0.0 cannot resolve.
        conflict = self.select(
            "update", "both", "base@2.0.0", "conflict", catalog, pin, success=False
        )
        self.assertIn(b"SPX-PR603", conflict.stderr)
        self.assertFalse((self.consumer / "conflict").exists())
        self.assertEqual(inventory(self.consumer / "both"), complete)

        # The same selection repeats exactly, and use needs no catalog.
        self.select("install", "app", "left@1.0.0", "again", catalog, pin)
        self.assertEqual(inventory(self.consumer / "again"), installed)
        shutil.rmtree(catalog)
        for name, value in (("again", b"41\n"), ("both", b"83\n")):
            self.spx("lock", name, "--verify")
            self.assertEqual(self.spx("run", name).stdout, value)
        self.assertEqual(inventory(self.consumer / "both"), complete)

    def test_stale_changed_and_failing_producers_leave_the_store_unchanged(self):
        self.library("left", 1)
        project = self.producer / "left"
        source, tests = project / "src/left.spx", project / "src/tests.spx"
        good_source, good_tests = source.read_text(), tests.read_text()
        held = inventory(self.store)
        catalog = inventory(self.producer / "leaf")
        review = self.review("left")

        # An extra contract keeps the result and the tests, but changes the source.
        changed = good_source.replace(
            "fn value() -> i64", "fn value() -> i64 ensures result == 41"
        )
        self.assertNotEqual(changed, good_source)
        self.edit(source, changed)
        stale = self.spx("lock", project, "--verify", success=False)
        self.assertIn(b"SPX-J123", stale.stderr)
        self.publish_project("left", refuse="SPX-J123")
        self.assertEqual(inventory(self.store), held)

        # With a current lock the project is valid, but the old review is not.
        self.spx("lock", project, "--write")
        self.assertNotEqual(self.review("left"), review)
        self.publish_project("left", approve=review, refuse="review")
        self.assertEqual(inventory(self.store), held)

        # A changed capability cannot ride an earlier authorization.
        self.edit(
            source, good_source.replace("export v1", "permit { clock.read }\nexport v1")
        )
        self.publish_project("left", approve=review, refuse="refused:")
        self.assertEqual(inventory(self.store), held)
        source.write_text(good_source)
        manifest = project / "semaprax.toml"
        production = manifest.read_text()
        # A dependency scoped to tests cannot satisfy a production import.
        manifest.write_text(
            production.replace("[dependencies]", "[test-dependencies]").replace(
                "[dependency-sources]", "[test-dependency-sources]"
            )
        )
        self.spx("lock", project, "--write", success=False)
        self.publish_project("left", approve=review, refuse="refused:")
        self.assertEqual(inventory(self.store), held)
        manifest.write_text(production)
        self.edit(source, good_source.replace("from base as", "from absent as"))
        self.spx("lock", project, "--write", success=False)
        self.publish_project("left", approve=review, refuse="refused:")
        self.assertEqual(inventory(self.store), held)

        # A current lock cannot stand in for a passing author test.
        source.write_text(good_source)
        self.edit(tests, good_tests.replace("== 41", "== 42"))
        self.assertNotEqual(tests.read_text(), good_tests)
        self.spx("lock", project, "--write")
        self.spx("lock", project, "--verify")
        self.publish_project("left", refuse="left.tests.test_value")
        self.assertEqual(inventory(self.store), held)
        self.assertEqual(inventory(self.producer / "leaf"), catalog)

        # The restored project still matches its first review and publishes.
        tests.write_text(good_tests)
        self.spx("lock", project, "--write")
        self.assertEqual(
            self.publish_project("left", approve=review)["status"], "published"
        )

    def test_replay_recomputes_capabilities_even_with_a_current_envelope_digest(self):
        self.library("left", 1)
        raw = self.spx("package", "subject", "--project", self.producer / "left").stdout
        schema = json.loads(raw)["schema"]
        payload = raw.split(b',"payload":', 1)[1][:-1]
        changed = payload.replace(
            b'"capabilities":[]', b'"capabilities":["clock.read"]', 1
        )
        self.assertNotEqual(payload, changed)

        def encode(data):
            digest = hashlib.sha256(
                schema.encode() + b"\0" + struct.pack("<Q", len(data)) + data
            ).hexdigest()
            return (
                f'{{"schema":"{schema}","digest":"sha256:{digest}","bytes":{len(data)},"payload":'.encode()
                + data
                + b"}"
            )

        self.assertEqual(encode(payload), raw)
        forged = self.consumer / "forged.json"
        forged.write_bytes(encode(changed))
        result = self.spx(
            "package",
            "catalog",
            "--out",
            "untrusted",
            "--issued",
            "1000",
            "--expires",
            "2000",
            forged,
            success=False,
        )
        self.assertIn(b"SPX-PL603: subject verification failed", result.stderr)
        self.assertFalse((self.consumer / "untrusted").exists())

    def test_a_missing_object_cannot_replace_the_prior_catalog(self):
        self.publish_library("left", 1)
        self.snapshot("prior")
        catalog = inventory(self.producer / "prior")
        release = json.loads((self.store / "releases/base@1.0.0.json").read_bytes())
        held = self.store / "objects" / (release["subject"][7:] + ".json")
        aside = self.producer / "aside.json"
        held.rename(aside)
        self.snapshot("next", refuse=held.name)
        self.assertFalse((self.producer / "next").exists())
        self.assertEqual(inventory(self.producer / "prior"), catalog)

        # Even another independently valid object for the same coordinate
        # cannot replace the implementation the producer was tested with.
        other = self.producer / "other.spx"
        self.edit(other, BASE.replace("40", "39"))
        alternate = self.spx("package", "subject", other, "--version", "1.0.0").stdout
        changed = self.producer / "changed.json"
        changed.write_bytes(alternate)
        left = json.loads((self.store / "releases/left@1.0.0.json").read_bytes())
        library = self.store / "objects" / (left["subject"][7:] + ".json")
        different = self.consumer / "different"
        result = self.spx(
            "package",
            "catalog",
            "--out",
            different,
            "--issued",
            "1000",
            "--expires",
            "2000",
            library,
            changed,
        )
        pin = json.loads(result.stdout)["pin"]
        self.write_project(
            self.consumer / "app",
            APP_MANIFEST,
            {"app.spx": APP_LEFT, "tests.spx": APP_TESTS},
        )
        self.select(
            "install", "app", "left@1.0.0", "wrong", different, pin, success=False
        )
        self.assertFalse((self.consumer / "wrong").exists())

        # Restoring that one object is enough, so nothing else caused the refusal.
        aside.rename(held)
        self.snapshot("next")
        self.assertEqual(inventory(self.producer / "next"), catalog)


if __name__ == "__main__":
    unittest.main()
