#!/usr/bin/env python3
"""Publish libraries and a framework over one shared package, then use them offline.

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
SUBJECT_V5 = "semaprax.offline-semantic-package-subject.v5"
SUBJECT_V6 = "semaprax.offline-semantic-package-subject.v6"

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
FRAMEWORK_LEFT = """module framework;
use function @id("left.value") from left as left_value;
export v1 {
    function "framework.value";
    effects {}
}
@id("framework.value") fn value() -> i64 { left_value() }
@id("framework.main") fn main() -> i64 { 0 }
"""
FRAMEWORK_BOTH = FRAMEWORK_LEFT.replace(
    "export v1", 'use function @id("right.value") from right as right_value;\nexport v1'
).replace("{ left_value() }", "{ left_value() + right_value() }")
APP_FRAMEWORK = """module consumer.app;
use function @id("framework.value") from framework as framework_value;
@id("consumer.main") fn main() -> i64 { framework_value() }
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


def compact(value):
    """The sorted, unescaped JSON that producer payloads use."""
    return json.dumps(
        value, sort_keys=True, separators=(",", ":"), ensure_ascii=False
    ).encode()


def envelope(schema, data):
    """Wrap payload bytes with a correct length and digest."""
    digest = hashlib.sha256(
        schema.encode() + b"\0" + struct.pack("<Q", len(data)) + data
    ).hexdigest()
    head = f'{{"schema":"{schema}","digest":"sha256:{digest}","bytes":{len(data)}'
    return head.encode() + b',"payload":' + data + b"}"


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
        names = ("base", "framework", "left", "right")
        grants = [f"--grant={name}={granted}" for name in names]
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

    def publish_project(
        self, name, approve=None, version="1.0.0", project=None, **kw
    ):
        return self.tool(
            "publish-project", "--compiler", SPX, "--token-file", self.token,
            "--package", name, "--version", version,
            "--project", project or self.producer / name,
            *(("--approve", approve) if approve else ()), **kw,
        )  # fmt: skip

    def review(self, name):
        """Review a library over base 1.0.0 and return the digest to approve."""
        receipt = self.reviewed(name, {"base": "^1.0.0"})
        self.assertEqual(receipt["inputs"][0]["version"], "1.0.0")
        return receipt["review"]

    def reviewed(self, name, dependencies, **where):
        """Review without publishing and return the whole receipt."""
        held = inventory(self.store)
        receipt = self.publish_project(name, **where)
        self.assertRegex(receipt["review"], DIGEST)
        self.assertEqual(receipt["minimum_compiler"], "0.14.0")
        self.assertEqual(
            receipt["dependencies"],
            [{"package": k, "range": v} for k, v in sorted(dependencies.items())],
        )
        self.assertEqual(receipt["capabilities"], [])
        self.assertEqual(
            receipt["targets"], {"native64": "available", "wasm32": "available"}
        )
        self.assertNotEqual(receipt.get("status"), "published")
        self.assertEqual(inventory(self.store), held)
        return receipt

    def release(self, name, dependencies, **where):
        """Review, then publish exactly what was reviewed."""
        receipt = self.reviewed(name, dependencies, **where)
        done = self.publish_project(name, approve=receipt["review"], **where)
        self.assertEqual(done["status"], "published")
        return receipt

    def published(self, name, version="1.0.0"):
        """The stored subject bytes of a release and their digest."""
        record = self.store / f"releases/{name}@{version}.json"
        digest = json.loads(record.read_bytes())["subject"]
        raw = (self.store / "objects" / (digest[7:] + ".json")).read_bytes()
        self.assertEqual(digest, "sha256:" + hashlib.sha256(raw).hexdigest())
        return raw, digest

    def publish_library(self, name, step):
        self.library(name, step)
        project = self.producer / name
        before = inventory(project)
        receipt = self.publish_project(name, approve=self.review(name))
        self.assertEqual(receipt["status"], "published")
        self.assertEqual(inventory(project), before)

    def snapshot(self, name, *more, **kw):
        return self.tool(
            "snapshot", "--compiler", SPX, "--out", self.producer / name,
            "--issued", "1000", "--expires", "2000", *more, **kw,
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
        source = LIBRARY.replace("STEP", str(step))
        leaf = (self.producer / "leaf", self.leaf["pin"])
        self.produce(name, "base", source, 40 + step, leaf)

    def produce(self, name, dependency, source, expected, catalog):
        """Install one published dependency into a new locked producer Project."""
        draft, project = self.producer / (name + "-draft"), self.producer / name

        def fill(text):
            return text.replace("NAME", name).replace("EXPECTED", str(expected))

        self.write_project(
            draft,
            fill(LIBRARY_MANIFEST).replace("base = ", dependency + " = "),
            {name + ".spx": fill(source), "tests.spx": fill(LIBRARY_TESTS)},
        )
        self.select("install", draft, dependency + "@1.0.0", project, *catalog)
        self.spx("lock", project, "--verify")
        self.spx("test", project)

    def adopt(self, project, coordinate, out, catalog):
        """Update a locked Project through its review. Return the plan."""
        target = self.consumer / out
        plan = json.loads(
            self.select("update", project, coordinate, out, *catalog).stdout
        )
        self.assertFalse(plan["published"])
        self.assertFalse(target.exists())
        approval = ("--approve", plan["review"])
        done = self.select("update", project, coordinate, out, *catalog, *approval)
        self.assertEqual(json.loads(done.stdout), {**plan, "published": True})
        return plan

    def revise(self, project, name, expected, version=None, source=None):
        """Edit a producer's version, source or expected result, then relock."""
        if version is not None:
            manifest = project / "semaprax.toml"
            text = manifest.read_text()
            self.assertEqual(text.count('\nversion = "1.0.0"\n'), 1)
            manifest.write_text(
                text.replace('\nversion = "1.0.0"\n', f'\nversion = "{version}"\n')
            )
        if source is not None:
            self.edit(project / "src" / (name + ".spx"), source.replace("NAME", name))
        tests = LIBRARY_TESTS.replace("NAME", name).replace("EXPECTED", str(expected))
        self.edit(project / "src/tests.spx", tests)
        self.spx("lock", project, "--write")
        self.spx("lock", project, "--verify")

    def refuse_update(self, project, coordinate, out, catalog):
        """An update with no consistent selection must leave no output."""
        result = self.select(
            "update", project, coordinate, out, *catalog, success=False
        )
        self.assertIn(b"SPX-PR603", result.stderr)
        self.assertFalse((self.consumer / out).exists())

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

        self.assertEqual(envelope(schema, payload), raw)
        forged = self.consumer / "forged.json"
        forged.write_bytes(envelope(schema, changed))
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

    def test_a_framework_over_two_libraries_is_an_ordinary_dependency(self):
        self.publish_library("left", 1)
        self.publish_library("right", 2)
        libraries = (
            self.producer / "libraries",
            self.snapshot("libraries")["pin"],
        )
        self.produce("framework", "left", FRAMEWORK_LEFT, 41, libraries)
        first = self.producer / "framework-first"
        self.adopt(self.producer / "framework", "right@1.0.0", first, libraries)
        self.revise(first, "framework", 83, source=FRAMEWORK_BOTH)
        direct = {"left": "^1.0.0", "right": "=1.0.0"}
        receipt = self.release("framework", direct, project=first)

        # The review covers every package in the closure, each exactly once.
        raw, _ = self.published("framework")
        subject = json.loads(raw)
        payload = subject["payload"]
        self.assertEqual((subject["schema"], payload["schema"]), (SUBJECT_V6,) * 2)
        needs = {"base": [], "left": ["base"], "right": ["base"]}
        self.assertEqual(
            payload["inputs"],
            [
                {
                    "package": name,
                    "version": "1.0.0",
                    "sha256": self.published(name)[1],
                    "requires": requires,
                }
                for name, requires in needs.items()
            ],
        )
        self.assertEqual(receipt["inputs"], payload["inputs"])
        leaf, left, right = payload["objects"]
        self.assertEqual(leaf.encode(), self.published("base")[0])
        for name, held in (("left", left), ("right", right)):
            library = json.loads(self.published(name)[0])
            # A library over independent leaves keeps its earlier schema.
            self.assertEqual(library["schema"], SUBJECT_V5)
            self.assertEqual(
                held, {key: library["payload"][key] for key in ("manifest", "sources")}
            )

        # left 1.1.0 keeps the tested base. right 1.1.0 moves to another one.
        self.revise(
            self.producer / "left", "left", 43, "1.1.0", LIBRARY.replace("STEP", "3")
        )
        self.release("left", {"base": "^1.0.0"}, version="1.1.0")
        self.publish_base("1.1.0")
        middle = (self.producer / "middle", self.snapshot("middle")["pin"])
        moved = self.producer / "right-next"
        self.adopt(self.producer / "right", "base@1.1.0", moved, middle)
        self.revise(moved, "right", 42, "1.1.0")
        receipt = self.release(
            "right", {"base": "^1.0.0"}, version="1.1.0", project=moved
        )
        self.assertEqual(receipt["inputs"][0]["version"], "1.1.0")

        following = self.producer / "framework-next"
        self.adopt(first, "left@1.1.0", following, middle)
        self.revise(following, "framework", 85, "1.1.0")
        where = {"version": "1.1.0", "project": following}
        receipt = self.reviewed("framework", direct, **where)
        self.assertEqual(
            {row["package"]: row["version"] for row in receipt["inputs"]},
            {"base": "1.0.0", "left": "1.1.0", "right": "1.0.0"},
        )

        # Revoking base in a copy of the store withdraws every release over it,
        # even where the framework names base only through its libraries.
        live, self.store = self.store, self.producer / "revoked-store"
        shutil.copytree(live, self.store)
        self.tool(
            "revoke", "--token-file", self.token, "--package", "base",
            "--version", "1.0.0", "--reason", "withdrawn",
        )  # fmt: skip
        held = inventory(self.store)
        refusal = "pinned input base@1.0.0 is revoked"
        self.publish_project(
            "framework", approve=receipt["review"], refuse=refusal, **where
        )
        self.publish_project("framework", project=first, refuse=refusal)
        self.snapshot("withdrawn", refuse=refusal)
        self.assertFalse((self.producer / "withdrawn").exists())
        self.assertEqual(inventory(self.store), held)
        self.store = live

        # The live store still accepts the same review.
        done = self.publish_project("framework", approve=receipt["review"], **where)
        self.assertEqual(done["status"], "published")
        final = self.snapshot("catalog")
        self.assertEqual(final["count"], 8)

        # left was tested with base 1.0.0 and right 1.1.0 with base 1.1.0.
        held, project = inventory(self.store), inventory(following)
        self.refuse_update(
            following,
            "right@1.1.0",
            self.producer / "mixed",
            (self.producer / "catalog", final["pin"]),
        )
        self.assertEqual(inventory(self.store), held)
        self.assertEqual(inventory(following), project)

        # From here the consumer has only the catalog and its pin.
        catalog = (self.consumer / "catalog", final["pin"])
        shutil.copytree(self.producer / "catalog", catalog[0])
        shutil.rmtree(self.producer)
        self.write_project(
            self.consumer / "app",
            APP_MANIFEST,
            {"app.spx": APP_FRAMEWORK, "tests.spx": APP_TESTS},
        )
        result = self.select("install", "app", "framework@1.0.0", "one", *catalog)
        self.assertEqual(
            [(r["package"], r["version"]) for r in json.loads(result.stdout)["packages"]],
            [(name, "1.0.0") for name in ("base", "framework", "left", "right")],
        )
        self.spx("lock", "one", "--verify")
        self.assertEqual(self.spx("run", "one").stdout, b"83\n")
        installed = inventory(self.consumer / "one")

        plan = self.adopt("one", "framework@1.1.0", "two", catalog)
        library = {"base": "^1.0.0"}
        self.assertEqual(
            [(r["name"], r["version"], r["range"], r["requires"]) for r in plan["after"]],
            [
                ("base", "1.0.0", None, {}),
                ("framework", "1.1.0", "=1.1.0", direct),
                ("left", "1.1.0", None, library),
                ("right", "1.0.0", None, library),
            ],
        )
        updated = inventory(self.consumer / "two")
        # No release of the framework was tested with this base.
        self.refuse_update("two", "base@1.1.0", "conflict", catalog)

        shutil.rmtree(catalog[0])
        for name, value, tree in (
            ("one", b"83\n", installed),
            ("two", b"85\n", updated),
        ):
            self.spx("lock", name, "--verify")
            self.assertEqual(self.spx("run", name).stdout, value)
            self.assertEqual(inventory(self.consumer / name), tree)

    def test_blocked_releases_can_be_left_out_of_a_closed_catalog(self):
        # framework -> left -> base 1.0.0, while right was tested with 1.1.0.
        self.publish_library("left", 1)
        self.library("right", 2)
        self.publish_base("1.1.0")
        libraries = (self.producer / "libraries", self.snapshot("libraries")["pin"])
        self.produce("framework", "left", FRAMEWORK_LEFT, 41, libraries)
        self.release("framework", {"left": "^1.0.0"})
        moved = self.producer / "right-moved"
        self.adopt(self.producer / "right", "base@1.1.0", moved, libraries)
        self.release("right", {"base": "^1.0.0"}, project=moved)

        # With nothing revoked, the option changes no catalog byte.
        strict = self.snapshot("strict")
        same = self.snapshot("same", "--exclude-blocked")
        self.assertEqual(same["pin"], strict["pin"])
        self.assertEqual(
            (same["count"], same["revoked"], same["blocked"], same["excluded"]),
            (5, 0, 0, []),
        )

        # Another author owns base, so the library author cannot withdraw it.
        owner = self.producer / "base.token"
        owner.write_bytes(secrets.token_bytes(32))
        owner.chmod(0o600)
        old, new = (
            "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest()
            for path in (self.token, owner)
        )
        self.tool("grant", "--namespace", "base", "--digest", new, "--replaces", old)

        def revoke(version, token, **kw):
            self.tool(
                "revoke", "--token-file", token, "--package", "base",
                "--version", version, "--reason", "wrong value", **kw,
            )  # fmt: skip

        revoke("1.0.0", self.token, refuse="does not authorize")
        revoke("1.0.0", owner)
        held = inventory(self.store)

        # The default still refuses the whole export.
        self.snapshot(
            "refused",
            refuse="cannot include framework@1.0.0: pinned input base@1.0.0 is revoked",
        )
        self.assertFalse((self.producer / "refused").exists())
        receipt = self.snapshot("catalog", "--exclude-blocked")
        self.assertEqual(
            (receipt["count"], receipt["revoked"], receipt["blocked"]), (2, 1, 2)
        )

        def blocked(name, dependency):
            return {
                "coordinate": name + "@1.0.0",
                "namespace": name,
                "status": "blocked",
                "revoked_inputs": [
                    {"coordinate": "base@1.0.0", "dependency": dependency}
                ],
            }

        self.assertEqual(
            receipt["excluded"],
            [
                {
                    "coordinate": "base@1.0.0",
                    "namespace": "base",
                    "status": "revoked",
                    "reason": "wrong value",
                },
                blocked("framework", "transitive"),
                blocked("left", "direct"),
            ],
        )
        catalog = inventory(self.producer / "catalog")
        index = json.loads(catalog["index.json"])
        self.assertEqual(
            {(r["package"], r["version"], r["digest"]) for r in index["packages"]},
            {
                ("base", "1.1.0", self.published("base", "1.1.0")[1]),
                ("right", "1.0.0", self.published("right")[1]),
            },
        )
        again = self.snapshot("again", "--exclude-blocked")
        self.assertEqual(
            (again["pin"], again["excluded"]), (receipt["pin"], receipt["excluded"])
        )
        self.assertEqual(inventory(self.producer / "again"), catalog)

        # Damage to a revoked, blocked or retained release refuses the export.
        def refuse_damage(path, data, refusal):
            original = path.read_bytes()
            path.unlink()
            if data is not None:
                path.write_bytes(data)
            self.snapshot("damaged", "--exclude-blocked", refuse=refusal)
            self.assertFalse((self.producer / "damaged").exists())
            path.write_bytes(original)

        for name, version in (("base", "1.0.0"), ("left", "1.0.0"), ("right", "1.0.0")):
            raw, digest = self.published(name, version)
            path = self.store / "objects" / (digest[7:] + ".json")
            with self.subTest(name):
                refuse_damage(path, None, path.name)
                refuse_damage(path, raw + b"\n", "stored package bytes changed")
        refuse_damage(
            self.store / "releases/left@1.0.0.json", None,
            "pinned input left@1.0.0 is not published in this store",
        )  # fmt: skip
        refuse_damage(
            self.store / "releases/base@1.0.0.json", None,
            "revocation does not match release",
        )  # fmt: skip
        refuse_damage(
            self.store / "revocations/base@1.0.0.json", b"{}\n",
            "unexpected record schema",
        )  # fmt: skip
        self.assertEqual(inventory(self.store), held)

        # An occupied destination keeps its bytes.
        self.snapshot("catalog", "--exclude-blocked", refuse="compiler refused")
        self.assertEqual(inventory(self.producer / "catalog"), catalog)

        # Once every release is revoked or blocked there is nothing to export.
        live, self.store = self.store, self.producer / "emptied-store"
        shutil.copytree(live, self.store)
        revoke("1.1.0", owner)
        self.snapshot("empty", "--exclude-blocked", refuse="a catalog needs 1 to 64")
        self.assertFalse((self.producer / "empty").exists())
        self.store = live
        self.assertEqual(inventory(self.store), held)

        # The consumer has only the catalog and its pin.
        selected = (self.consumer / "catalog", receipt["pin"])
        shutil.copytree(self.producer / "catalog", selected[0])
        shutil.rmtree(self.producer)
        self.write_project(
            self.consumer / "app",
            APP_MANIFEST,
            {"app.spx": APP_LEFT.replace("left", "right"), "tests.spx": APP_TESTS},
        )
        for name in ("left", "framework"):
            self.select(
                "install", "app", name + "@1.0.0", "denied", *selected, success=False
            )
            self.assertFalse((self.consumer / "denied").exists())
        result = self.select("install", "app", "right@1.0.0", "ready", *selected)
        self.assertEqual(
            [(r["package"], r["version"]) for r in json.loads(result.stdout)["packages"]],
            [("base", "1.1.0"), ("right", "1.0.0")],
        )
        shutil.rmtree(selected[0])
        self.spx("lock", "ready", "--verify")
        self.assertEqual(self.spx("run", "ready").stdout, b"42\n")

    def test_replay_rebuilds_every_input_of_a_two_level_producer(self):
        self.publish_library("left", 1)
        pin = self.snapshot("libraries")["pin"]
        libraries = (self.producer / "libraries", pin)
        self.produce("framework", "left", FRAMEWORK_LEFT, 41, libraries)
        raw = self.spx(
            "package", "subject", "--project", self.producer / "framework"
        ).stdout
        payload = json.loads(raw)["payload"]
        # The encoder is exact, so each refusal below comes from its one change.
        self.assertEqual(envelope(SUBJECT_V6, compact(payload)), raw)
        self.assertEqual(
            [(r["package"], r["requires"]) for r in payload["inputs"]],
            [("base", []), ("left", ["base"])],
        )

        # Another valid subject for base 1.0.0 that left was not tested with.
        other = self.producer / "other.spx"
        self.edit(other, BASE.replace("40", "39"))
        other = self.spx("package", "subject", other, "--version", "1.0.0").stdout
        other_digest = "sha256:" + hashlib.sha256(other).hexdigest()

        def substitute(p):
            p["objects"][0] = other.decode()

        def substitute_and_repin(p):
            substitute(p)
            p["inputs"][0]["sha256"] = other_digest

        def omit(p):
            del p["objects"][0], p["inputs"][0]

        def repeat(p):
            p["objects"].append(p["objects"][1])
            p["inputs"].append(p["inputs"][1])

        def reorder(p):
            p["objects"].reverse()
            p["inputs"].reverse()

        def hide_edge(p):
            p["inputs"][1]["requires"] = []

        def cycle(p):
            # base becomes a producer over left, which is a producer over base.
            swap = {"base": "left", "left": "base"}

            def swapped(text):
                return re.sub(r"\b(?:base|left)\b", lambda m: swap[m[0]], text)

            library = p["objects"][1]
            p["objects"][0] = {
                "manifest": swapped(library["manifest"]),
                "sources": [swapped(text) for text in library["sources"]],
            }
            p["inputs"][0]["requires"] = ["left"]

        def change_source(p):
            sources = p["objects"][1]["sources"]
            changed = sources[0].replace("+ 1", "+ 9")
            self.assertNotEqual(changed, sources[0])
            sources[0] = changed

        def mistype(p):
            p["objects"][1] = 1

        def extend(p):
            p["objects"][1]["path"] = "left"

        # Repin a valid native-only library. The framework requires both
        # targets, so reconstruction must refuse the narrower dependency.
        native = json.loads(self.published("left")[0])["payload"]
        native["manifest"] += '\n[targets]\nmatrix = ["native64"]\n'
        native["targets"]["wasm32"] = "unavailable"
        native_wire = envelope(SUBJECT_V5, compact(native))
        path = self.consumer / "native.json"
        path.write_bytes(native_wire)
        self.spx(
            "package", "catalog", "--out", "native-only",
            "--issued", "1000", "--expires", "2000", path,
        )

        def target_mismatch(p):
            p["objects"][1]["manifest"] = native["manifest"]
            p["inputs"][1]["sha256"] = "sha256:" + hashlib.sha256(native_wire).hexdigest()

        def future_compiler(p):
            child = p["objects"][1]
            child["manifest"] = child["manifest"].replace("0.14.0", "999.0.0")

        def too_large(p):
            p["objects"][1]["sources"][0] += " " * (4 * 1024 * 1024)

        def claim_capability(p):
            p["capabilities"] = ["clock.read"]

        forged = self.consumer / "forged.json"
        for change in (
            substitute, substitute_and_repin, omit, repeat, reorder, hide_edge,
            cycle, change_source, mistype, extend, claim_capability,
            target_mismatch, future_compiler, too_large,
        ):  # fmt: skip
            with self.subTest(change.__name__):
                value = json.loads(compact(payload))
                change(value)
                self.assertNotEqual(value, payload)
                forged.write_bytes(envelope(SUBJECT_V6, compact(value)))
                result = self.spx(
                    "package", "catalog", "--out", "untrusted",
                    "--issued", "1000", "--expires", "2000", forged, success=False,
                )  # fmt: skip
                self.assertEqual(result.returncode, 1)
                diagnostic = {
                    future_compiler: rb"SPX-J147",
                    too_large: rb"SPX-PL606",
                    target_mismatch: rb"SPX-PL603",
                }.get(change, rb"SPX-PL60[1-7]")
                self.assertRegex(result.stderr, diagnostic + rb": subject verification failed")
                self.assertFalse((self.consumer / "untrusted").exists())


if __name__ == "__main__":
    unittest.main()
