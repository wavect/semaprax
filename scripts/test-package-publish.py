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
# Each pass copies all of the text built so far.
PREPENDS = PROVIDER + """@id("vendor.math.repeat_length") fn repeat_length(count: i64)->i64 {
    let mut text = "";
    let mut left = count;
    while left > 0 {
        text = string_concat("x", text);
        left = left - 1;
        0
    }
    string_len(text)
}
@id("vendor.math.test_repeat_length") fn test_repeat_length()->i64 { if repeat_length(3) == 3 { 0 } else { 1 } }
"""
APPENDS = PREPENDS.replace('string_concat("x", text)', 'string_concat(text, "x")')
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

    def publish(
        self, source, version="1.0.0", token=None, package="vendor.math", quality=None, **kw
    ):
        return self.tool(
            "publish", "--compiler", SPX, "--token-file", token or self.token,
            "--package", package, "--version", version, "--source", source,
            *(("--quality-target", quality) if quality else ()), **kw,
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

    def project(self, text):
        app = self.consumer / "app"
        (app / "src").mkdir(parents=True)
        (app / "semaprax.toml").write_text(MANIFEST)
        (app / "src/app.spx").write_text(text)
        (app / "src/tests.spx").write_text(TESTS)
        self.spx("fmt", app / "src/app.spx")
        self.spx("fmt", app / "src/tests.spx")

    def install(self, version, out, catalog, pin, success=True):
        self.spx(
            "package", "install", self.consumer / "app", f"vendor.math@{version}", "--out", out,
            "--directory", self.consumer / catalog, "--pin", pin, "--at", "1500",
            success=success,
        )  # fmt: skip
        self.assertEqual((self.consumer / out).exists(), success)

    def test_quality_reports_the_same_checked_sites_without_running_tests(self):
        def inspect(path, target, human=False):
            args = [sys.executable, "-IB", SCRIPT, "quality", "--compiler", SPX,
                    "--source", path, "--target", target]
            if not human:
                args.append("--json")
            out = subprocess.run(args, cwd=self.producer, capture_output=True, timeout=300)
            self.assertEqual(out.returncode, 0, out.stderr)
            return out.stdout

        # A failing package test must not make static inspection fail.
        raw = PREPENDS.replace("if value() == 42", "if value() == 41")
        path = self.producer / "unformatted.spx"
        path.write_text(raw)
        before = inventory(self.store)
        first = inspect(path, "native")
        self.assertEqual(first, inspect(path, "native"))
        report = json.loads(first)
        self.assertEqual(report["decision"], "warn")
        self.assertEqual(report["source_sha256"], self.fingerprint(path))
        [warning] = report["warnings"]
        self.assertEqual(warning["function"], "vendor.math.repeat_length")
        start, end = (warning["location"][key] for key in ("start", "end"))
        self.assertEqual(path.read_bytes()[start:end], b'string_concat("x", text)')
        self.assertIn(b"possible growing copy", inspect(path, "native", human=True))
        path.write_text(APPENDS)
        linear = json.loads(inspect(path, "native"))
        self.assertEqual((linear["decision"], linear["warnings"]), ("pass", []))
        path.write_text(APPENDS.replace('string_concat(text, "x")', 'string_concat("x", "y")'))
        fixed = json.loads(inspect(path, "wasm"))
        self.assertEqual((fixed["decision"], fixed["warnings"]), ("pass", []))
        path.write_text("module vendor.math; fn main() -> i64 { 0 }")
        missing = json.loads(inspect(path, "native"))
        self.assertEqual(missing["decision"], "unavailable")
        self.assertEqual(inventory(self.store), before)

    def test_quality_groups_emitter_refusals_and_traces_export_calls(self):
        path = self.producer / "blocked.spx"
        path.write_text("""module vendor.math;
@id("vendor.one") fn one(n: i64) -> i64 yields i64 -> i64 {
    let v = yield n;
    v
}
@id("vendor.two") fn two(n: i64) -> i64 yields i64 -> i64 {
    let v = yield n;
    v
}
@id("vendor.helper") fn helper(n: i64) -> i64 { one(n) + two(n) }
@id("vendor.value") fn value() -> i64 { helper(1) }
@id("vendor.main") fn main() -> i64 { value() }
""")
        for target, code in [("native", "SPX-B116"), ("wasm", "SPX-W126")]:
            result = self.spx("package", "quality", path, "--target", target, "--json")
            report = json.loads(result.stdout)
            self.assertEqual(report["target"], target)
            self.assertEqual(report["decision"], "refuse")
            self.assertEqual(report["groups"], {code: 2})
            self.assertIn(["vendor.value", "vendor.helper", "vendor.one"], report["first_blockers"])
            self.assertEqual({row["id"] for row in report["blockers"]}, {"vendor.one", "vendor.two"})
            self.assertTrue(all(row["location"]["line"] > 0 for row in report["blockers"]))

    def test_quality_check_refuses_then_publishes_a_corrected_package(self):
        prepends = self.source("prepends.spx", PREPENDS)
        # No consumer needs the text. Compute its length directly so the
        # linked scalar export also needs no internal string owner (#4108).
        direct = PREPENDS[:PREPENDS.index("    let mut text")] + (
            "    if count > 0 { count } else { 0 }\n}\n"
        ) + PREPENDS[PREPENDS.index('@id("vendor.math.test_repeat_length")'):]
        counted = self.source("counted.spx", direct)
        empty = inventory(self.store)
        self.publish(prepends, quality="native", refuse="package quality")
        self.assertEqual(inventory(self.store), empty)

        # The check is opt-in, and a published release does not bypass it.
        self.assertEqual(self.publish(prepends)["status"], "published")
        held = inventory(self.store)
        self.publish(prepends, quality="native", refuse="package quality")
        self.assertEqual(inventory(self.store), held)

        corrected = self.publish(counted, version="1.1.0", quality="native")
        self.assertEqual(corrected["status"], "published")
        pin = self.snapshot("catalog")["pin"]
        shutil.copytree(self.producer / "catalog", self.consumer / "catalog")
        shutil.rmtree(self.producer)
        self.project(
            APP.replace("vendor.math.value", "vendor.math.repeat_length")
            .replace("as value;", "as repeat_length;")
            .replace("value()", "repeat_length(3)")
        )
        self.install("1.1.0", "installed", "catalog", pin)
        self.spx("lock", "installed", "--verify")
        self.assertEqual(self.spx("run", "installed").stdout, b"3\n")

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
        self.project(APP)
        self.install("1.0.0", "denied", "catalog-two", after["pin"], success=False)
        self.install("1.0.0", "denied", "catalog-two", pin, success=False)
        self.install("1.1.0", "current", "catalog-two", after["pin"])
        # Documented limit: an older unexpired pin still selects the release.
        self.install("1.0.0", "older", "catalog-one", pin)
        for name in ("catalog-one", "catalog-two"):
            shutil.rmtree(self.consumer / name)
        for name, value in (("current", b"43\n"), ("older", b"42\n")):
            self.spx("lock", name, "--verify")
            self.assertEqual(self.spx("run", name).stdout, value)


if __name__ == "__main__":
    unittest.main()
