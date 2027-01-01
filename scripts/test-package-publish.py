#!/usr/bin/env python3
"""Local publish, install, retry and revocation round trip.

Set SPX to an absolute compiler path and TMPDIR to absolute private scratch.
Credentials are random, exist only in the scratch directory and grant nothing
outside it. No network, signature or hosted service is involved.
"""

import hashlib
import json
import os
from pathlib import Path
import secrets
import shutil
import subprocess
import sys
import tempfile
import unittest

SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")
SCRIPT = Path(__file__).resolve().with_name("package-publish.py")
PROVIDER = """module vendor.math;
@id("vendor.math.value") fn value()->i64 ensures result == 42 { 42 }
@id("vendor.math.test_value") fn test_value()->i64 { if value() == 42 { 0 } else { 1 } }
@id("vendor.math.main") fn main()->i64 { 0 }
"""
APP = """module consumer.app;
use function @id("vendor.math.value") from vendor.math as value;
@id("consumer.main") fn main()->i64 { value() }
"""
TESTS = """module consumer.tests;
@id("consumer.tests.main") fn main()->i64 { 0 }
"""
MANIFEST = """schema = "semaprax.manifest.v1"

[package]
name = "consumer"
version = "0.1.0"

[modules]
entry = "consumer.app"
sources = ["src/app.spx", "src/tests.spx"]
tests = ["consumer.tests"]

[exports]
web = ["consumer.main"]

[dependencies]
vendor.math = "^1.0.0"
"""


def inventory(root):
    return {
        str(p.relative_to(root)): p.read_bytes()
        for p in root.rglob("*")
        if p.is_file() and p.name != "lock"
    }


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and TMPDIR and Path(TMPDIR).is_absolute(),
    "absolute SPX and TMPDIR required",
)
class PackagePublish(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory(prefix="package-publish-", dir=TMPDIR)
        self.addCleanup(work.cleanup)
        root = Path(work.name).resolve()
        self.producer, self.consumer = root / "producer", root / "consumer"
        self.producer.mkdir(mode=0o700)
        self.consumer.mkdir(mode=0o700)
        self.store = self.producer / "store"
        self.token = self.credential("vendor.token")
        self.other = self.credential("other.token")
        self.tool(
            "init",
            "--grant", "vendor=" + self.fingerprint(self.token),
            "--grant", "other=" + self.fingerprint(self.other),
        )  # fmt: skip
        self.good = self.source("good.spx", PROVIDER)

    def credential(self, name):
        path = self.producer / name
        path.write_bytes(secrets.token_bytes(32))
        path.chmod(0o600)
        return path

    @staticmethod
    def fingerprint(path):
        return "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest()

    def spx(self, *args, cwd=None, success=True):
        out = subprocess.run(
            [SPX, *map(str, args)],
            cwd=cwd or self.consumer,
            capture_output=True,
            timeout=300,
        )
        self.assertEqual(out.returncode == 0, success, (args, out.stdout, out.stderr))
        return out

    def source(self, name, text):
        path = self.producer / name
        path.write_text(text)
        self.spx("fmt", path)
        return path

    def tool(self, verb, *args, refuse=None):
        out = subprocess.run(
            [sys.executable, "-IB", SCRIPT, verb, "--store", self.store, *args],
            cwd=self.producer,
            capture_output=True,
            timeout=600,
        )
        if refuse is None:
            self.assertEqual(out.returncode, 0, (verb, args, out.stderr))
            return json.loads(out.stdout)
        self.assertEqual(out.returncode, 1, (verb, args, out.stdout, out.stderr))
        self.assertEqual(out.stdout, b"")
        self.assertIn(refuse.encode(), out.stderr)
        return None

    def publish(self, source, version="1.0.0", token=None, package="vendor.math", **kw):
        return self.tool(
            "publish", "--compiler", SPX, "--token-file", token or self.token,
            "--package", package, "--version", version, "--source", source, **kw,
        )  # fmt: skip

    def revoke(self, version, token=None, **kw):
        return self.tool(
            "revoke", "--token-file", token or self.token, "--package", "vendor.math",
            "--version", version, "--reason", "fixture withdrawal", **kw,
        )  # fmt: skip

    def snapshot(self, name, **kw):
        return self.tool(
            "snapshot", "--compiler", SPX, "--out", self.producer / name,
            "--issued", "1000", "--expires", "2000", **kw,
        )  # fmt: skip

    def test_refusals_leave_the_store_unchanged(self):
        empty = inventory(self.store)
        contract = self.source("contract.spx", PROVIDER.replace("{ 42 }", "{ 41 }"))
        failing = self.source("failing.spx", PROVIDER.replace("{ 0 } else", "{ 7 } else"))
        untested = self.source(
            "untested.spx",
            "\n".join(x for x in PROVIDER.split("\n") if "test_value" not in x),
        )
        invalid = self.producer / "invalid.spx"
        invalid.write_text(PROVIDER.replace("{ 42 }", "{ true }"))
        self.publish(contract, refuse="ensures")
        self.publish(failing, refuse="vendor.math.test_value")
        self.publish(untested, refuse="no `fn test_<name>()`")
        self.publish(invalid, refuse="compiler refused `test package.spx`")
        self.publish(self.good, token=self.other, refuse="does not authorize")
        # A granted name cannot carry a module from another namespace.
        self.publish(
            self.good,
            token=self.other,
            package="other.math",
            refuse="source declares module vendor.math",
        )
        # A shared prefix without a dot is a different namespace.
        self.publish(self.good, package="vendorish.math", refuse="does not authorize")
        self.token.chmod(0o644)
        self.publish(self.good, refuse="mode 0600")
        self.token.chmod(0o600)
        self.snapshot("empty", refuse="unrevoked releases")
        self.assertEqual(inventory(self.store), empty)

    def test_corrupt_metadata_and_linked_store_fail_closed(self):
        self.publish(self.good)
        record = self.store / "releases/vendor.math@1.0.0.json"
        original = record.read_bytes()
        for field, value in [("subject", "sha256:../../outside"), ("version", "9.0.0"), ("namespace", "other")]:
            damaged = json.loads(original)
            damaged[field] = value
            record.write_text(json.dumps(damaged, sort_keys=True, separators=(",", ":")) + "\n")
            self.snapshot("bad-" + field, refuse="release")
            self.assertFalse((self.producer / ("bad-" + field)).exists())
        record.write_bytes(original)
        linked = self.producer / "linked-store"
        linked.symlink_to(self.store, target_is_directory=True)
        out = subprocess.run([sys.executable, "-IB", SCRIPT, "snapshot", "--store", linked,
                              "--compiler", SPX, "--out", self.producer / "linked-output",
                              "--issued", "1000", "--expires", "2000"],
                             cwd=self.producer, capture_output=True, timeout=600)
        self.assertNotEqual(out.returncode, 0)
        self.assertEqual(out.stdout, b"")
        self.assertFalse((self.producer / "linked-output").exists())

    def test_round_trip_retry_and_revocation(self):
        first = self.publish(self.good)
        self.assertEqual(first["status"], "published")
        held = inventory(self.store)
        self.assertEqual(
            self.publish(self.good), {**first, "status": "already-published"}
        )
        changed = self.source("changed.spx", PROVIDER.replace("42", "43"))
        self.publish(changed, refuse="immutable")
        self.assertEqual(inventory(self.store), held)
        # Model a stop after the object write and before the release commit.
        (self.store / "releases/vendor.math@1.0.0.json").unlink()
        self.snapshot("uncommitted", refuse="unrevoked releases")
        self.assertEqual(self.publish(self.good), first)
        self.assertEqual(inventory(self.store), held)
        self.publish(changed, version="1.1.0")

        pin = self.snapshot("catalog-one")["pin"]
        self.revoke("1.0.0", token=self.other, refuse="does not authorize")
        self.assertEqual(self.revoke("1.0.0")["status"], "revoked")
        self.assertEqual(self.revoke("1.0.0")["status"], "already-revoked")
        self.publish(self.good, refuse="is revoked")
        after = self.snapshot("catalog-two")
        self.assertEqual((after["count"], after["revoked"]), (1, 1))

        # The consumer gets the catalogs and pins. All producer state is gone.
        for name in ("catalog-one", "catalog-two"):
            shutil.copytree(self.producer / name, self.consumer / name)
        shutil.rmtree(self.producer)
        app = self.consumer / "app"
        (app / "src").mkdir(parents=True)
        (app / "semaprax.toml").write_text(MANIFEST)
        (app / "src/app.spx").write_text(APP)
        (app / "src/tests.spx").write_text(TESTS)
        self.spx("fmt", app / "src/app.spx")
        self.spx("fmt", app / "src/tests.spx")

        def install(version, out, catalog, pin, success=True):
            self.spx(
                "package", "install", app, f"vendor.math@{version}", "--out", out,
                "--directory", self.consumer / catalog, "--pin", pin, "--at", "1500",
                success=success,
            )  # fmt: skip
            self.assertEqual((self.consumer / out).exists(), success)

        install("1.0.0", "denied", "catalog-two", after["pin"], success=False)
        install("1.0.0", "denied", "catalog-two", pin, success=False)
        install("1.1.0", "current", "catalog-two", after["pin"])
        # Documented limit: an older unexpired pin still selects the release.
        install("1.0.0", "older", "catalog-one", pin)
        for name in ("catalog-one", "catalog-two"):
            shutil.rmtree(self.consumer / name)
        for name, value in (("current", b"43\n"), ("older", b"42\n")):
            self.spx("lock", name, "--verify")
            self.assertEqual(self.spx("run", name).stdout, value)


if __name__ == "__main__":
    unittest.main()
