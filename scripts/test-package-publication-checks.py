#!/usr/bin/env python3
"""Required generated checks for a standalone source package publication.

Set SPX to an absolute compiler path and TMPDIR to absolute private scratch.
Credentials are random, exist only in the scratch directory and grant nothing
outside it. No network, signature or hosted service is involved. Sampling is
evidence for the generated inputs only, never a proof.
"""

import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest

SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")
SCRIPT = Path(__file__).resolve().with_name("package-publish.py")
DIGEST = re.compile(r"sha256:[0-9a-f]{64}")
CHECKS = "semaprax.publish-checks.v1"
# Two named tests and one bounded postcondition that holds on every sample.
PASSING = """module vendor.math;

@id("vendor.math.double")
fn double(x: i64) -> i64
    requires -1000 <= x && x <= 1000
    ensures result == x + x
{
    x * 2
}

@id("vendor.math.test_double")
fn test_double() -> i64
{
    if double(21) == 42 { 0 } else { 1 }
}

@id("vendor.math.test_negative")
fn test_negative() -> i64
{
    if double(-4) == -8 { 0 } else { 1 }
}

@id("vendor.math.main")
fn main() -> i64
{
    0
}
"""
# The hand-written example passes. The postcondition is false at x = 0.
BOUNDARY = """module vendor.math;

@id("vendor.math.square")
fn square(x: i64) -> i64
    requires -1000 <= x && x <= 1000
    ensures result > 0
{
    x * x
}

@id("vendor.math.test_square")
fn test_square() -> i64
{
    if square(3) == 9 { 0 } else { 1 }
}

@id("vendor.math.main")
fn main() -> i64
{
    0
}
"""
# A passing named test with no postcondition anywhere in the file.
UNSTATED = """module vendor.math;

@id("vendor.math.double")
fn double(x: i64) -> i64
    requires -1000 <= x && x <= 1000
{
    x * 2
}

@id("vendor.math.test_double")
fn test_double() -> i64
{
    if double(21) == 42 { 0 } else { 1 }
}

@id("vendor.math.main")
fn main() -> i64
{
    0
}
"""
APP = """module consumer.app;
use function @id("vendor.math.double") from vendor.math as double;
@id("consumer.main") fn main()->i64 { double(21) }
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
class PublicationFixture(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory(prefix="package-checks-", dir=TMPDIR)
        self.addCleanup(work.cleanup)
        root = Path(work.name).resolve()
        self.producer, self.consumer = root / "producer", root / "consumer"
        self.producer.mkdir(mode=0o700)
        self.consumer.mkdir(mode=0o700)
        self.store = self.producer / "store"
        self.token = self.producer / "vendor.token"
        self.token.write_bytes(secrets.token_bytes(32))
        self.token.chmod(0o600)
        self.tool("init", "--grant", "vendor=" + self.fingerprint(self.token))

    @staticmethod
    def fingerprint(path):
        return "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest()

    def spx(self, *args, success=True):
        out = subprocess.run(
            [SPX, *map(str, args)], cwd=self.consumer, capture_output=True, timeout=300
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
        # A refusal prints no receipt of any kind.
        self.assertEqual(out.returncode, 1, (verb, args, out.stdout, out.stderr))
        self.assertEqual(out.stdout, b"")
        self.assertIn(refuse.encode(), out.stderr)
        return None

    def publish(self, source, version="1.0.0", required=True, **kw):
        return self.tool(
            "publish", "--compiler", SPX, "--token-file", self.token,
            "--package", "vendor.math", "--version", version, "--source", source,
            *(("--require-properties",) if required else ()), **kw,
        )  # fmt: skip

    def record(self, version="1.0.0"):
        return self.store / f"releases/vendor.math@{version}.json"

    def checked(self, receipt, tests):
        """One receipt with separate named test and generated check counts."""
        checks = receipt["checks"]
        self.assertEqual(
            set(checks),
            {"schema", "tests", "properties", "test_report", "property_report",
             "seed", "max_cases"},
        )  # fmt: skip
        self.assertEqual(
            (checks["schema"], checks["seed"], checks["max_cases"]), (CHECKS, 7, 64)
        )
        for key in ("tests", "properties"):
            self.assertIs(type(checks[key]), int, key)
        self.assertEqual(checks["tests"], tests)
        # One postcondition row cannot discharge more than the case budget.
        self.assertTrue(1 <= checks["properties"] <= 64, checks)
        for key in ("test_report", "property_report"):
            self.assertRegex(checks[key], DIGEST)
        self.assertNotEqual(checks["test_report"], checks["property_report"])
        return checks


class PackagePublicationChecks(PublicationFixture):
    def test_passing_package_publishes_and_retries_with_the_same_receipt(self):
        good = self.source("good.spx", PASSING)
        first = self.publish(good)
        self.assertEqual(first["status"], "published")
        self.assertEqual(first["source"], self.fingerprint(good))
        self.checked(first, tests=2)
        stored = {key: value for key, value in first.items() if key != "status"}
        self.assertEqual(json.loads(self.record().read_bytes()), stored)
        subject = self.store / "objects" / (first["subject"][7:] + ".json")
        self.assertEqual(self.fingerprint(subject), first["subject"])

        held = inventory(self.store)
        again = {**first, "status": "already-published"}
        self.assertEqual(self.publish(good), again)
        # A request without the policy never lowers what the record holds.
        self.assertEqual(self.publish(good, required=False), again)
        self.assertEqual(inventory(self.store), held)

        # The same bytes at another coordinate repeat the fixed sample.
        second = self.publish(good, version="1.0.1")
        self.assertEqual(second["status"], "published")
        self.assertEqual(second["checks"], first["checks"])
        self.assertNotEqual(second["subject"], first["subject"])

    def test_generated_property_failure_refuses_despite_a_passing_named_test(self):
        empty = inventory(self.store)
        boundary = self.source("boundary.spx", BOUNDARY)
        self.publish(boundary, refuse="compiler refused `properties package.spx`")
        self.assertEqual(inventory(self.store), empty)
        self.assertFalse(self.record().exists())

        # Its named example alone is enough for an ordinary publication.
        ordinary = self.publish(boundary, required=False)
        self.assertEqual(ordinary["status"], "published")
        self.assertNotIn("checks", ordinary)
        held = inventory(self.store)
        self.publish(boundary, refuse="published without required properties")
        self.publish(boundary, version="1.0.1", refuse="compiler refused `properties package.spx`")
        self.assertEqual(inventory(self.store), held)
        self.assertFalse(self.record("1.0.1").exists())

    def test_drift_after_catalog_validation_cannot_publish(self):
        spec = importlib.util.spec_from_file_location("publisher", SCRIPT)
        publisher = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(publisher)
        good = self.source("good.spx", PASSING)
        original = good.read_bytes()
        held = inventory(self.store)
        args = SimpleNamespace(
            command="publish", source=good, token_file=self.token, compiler=Path(SPX),
            package="vendor.math", version="1.0.0", store=self.store,
            quality_target=None, require_properties=True, require_proof=None,
        )
        checked_subject = publisher.checked_subject
        for change in ("source", "compiler"):
            with self.subTest(change=change):
                def checked_then_changed(*inputs):
                    result = checked_subject(*inputs)
                    if change == "source":
                        good.write_bytes(original + b"\n")
                    else:
                        # Select another file after checking. Never touch the real compiler.
                        args.compiler = good
                    return result

                publisher.checked_subject = checked_then_changed
                with self.assertRaisesRegex(publisher.Refused, change + " changed during verification"):
                    publisher.publish(args)
                self.assertEqual(inventory(self.store), held)
                good.write_bytes(original)
                args.compiler = Path(SPX)

    def test_invalid_stored_checks_never_satisfy_a_retry(self):
        good = self.source("good.spx", PASSING)
        receipt = self.publish(good)
        record = json.loads(self.record().read_bytes())
        for wrong in ({"tests": True}, {"properties": 0}, {"seed": 8},
                      {"property_report": receipt["checks"]["property_report"][:-1]},
                      {"extra": "field"}):
            with self.subTest(wrong=wrong):
                record["checks"] = {**receipt["checks"], **wrong}
                self.record().write_text(json.dumps(record, sort_keys=True, separators=(",", ":")) + "\n")
                held = inventory(self.store)
                self.publish(good, refuse="invalid publication checks")
                self.assertEqual(inventory(self.store), held)

    def test_zero_postcondition_checks_refuse(self):
        empty = inventory(self.store)
        unstated = self.source("unstated.spx", UNSTATED)
        self.publish(unstated, refuse="at least one discharged property case")
        self.assertEqual(inventory(self.store), empty)
        self.assertFalse(self.record().exists())
        # The named test passes, so only the required run was empty.
        ordinary = self.publish(unstated, required=False)
        self.assertEqual(ordinary["status"], "published")
        self.assertNotIn("checks", ordinary)

    def test_policy_upgrade_retry_does_not_reuse_a_weaker_release(self):
        good = self.source("good.spx", PASSING)
        weaker = self.publish(good, required=False)
        self.assertEqual(weaker["status"], "published")
        self.assertNotIn("checks", weaker)
        held = inventory(self.store)

        # The package would pass, but the held release never ran the checks.
        self.publish(good, refuse="published without required properties")
        self.assertEqual(inventory(self.store), held)
        self.assertEqual(
            self.publish(good, required=False), {**weaker, "status": "already-published"}
        )

        upgraded = self.publish(good, version="1.0.1")
        self.assertEqual(upgraded["status"], "published")
        self.checked(upgraded, tests=2)
        self.assertEqual(self.record().read_bytes(), held["releases/vendor.math@1.0.0.json"])

    def test_checked_release_installs_and_a_revocation_leaves_the_snapshot(self):
        good = self.source("good.spx", PASSING)
        first = self.publish(good)
        second = self.publish(good, version="1.1.0")
        self.assertEqual((first["status"], second["status"]), ("published", "published"))

        def snapshot(name):
            return self.tool(
                "snapshot", "--compiler", SPX, "--out", self.producer / name,
                "--issued", "1000", "--expires", "2000",
            )  # fmt: skip

        before = snapshot("catalog-one")
        self.assertEqual((before["count"], before["revoked"]), (2, 0))
        revoked = self.tool(
            "revoke", "--token-file", self.token, "--package", "vendor.math",
            "--version", "1.0.0", "--reason", "fixture withdrawal",
        )  # fmt: skip
        self.assertEqual(
            (revoked["status"], revoked["subject"]), ("revoked", first["subject"])
        )
        held = inventory(self.store)
        self.publish(good, refuse="is revoked")
        self.publish(good, required=False, refuse="is revoked")
        self.assertEqual(inventory(self.store), held)
        after = snapshot("catalog-two")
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
        install("1.1.0", "current", "catalog-two", after["pin"])
        # Documented limit: an older unexpired pin still selects the release.
        install("1.0.0", "older", "catalog-one", before["pin"])
        for name in ("catalog-one", "catalog-two"):
            shutil.rmtree(self.consumer / name)
        for name in ("current", "older"):
            self.spx("lock", name, "--verify")
            self.assertEqual(self.spx("run", name).stdout, b"42\n")


if __name__ == "__main__":
    unittest.main()
