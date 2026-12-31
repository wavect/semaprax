#!/usr/bin/env python3
"""Opt-in project contract CLI regression; SPX, PY and TMPDIR are absolute."""

import json
import os
from pathlib import Path
import shlex
import subprocess
import tempfile
import unittest

SPX = os.environ.get("SPX", "")
PY = os.environ.get("PY", "")
TMPDIR = os.environ.get("TMPDIR", "")

PROVIDER = """module vendor.math;
@id("vendor.math.step") fn step(x:i64)->i64
    requires x >= 0
    ensures result == x
{ x }
@id("vendor.math.main") fn main()->i64 ensures result == 0 { 0 }
"""
APP = """module consumer.app;
use function @id("vendor.math.step") from vendor.math as step;
use function @id("first.value") from consumer.first.leaf as first;
use function @id("second.value") from consumer.second.leaf as second;
@id("consumer.main") fn main()->i64 ensures result == 3 {
    step(0) + first() + second()
}
"""
FIRST = """module consumer.first.leaf;
@id("first.value") fn value()->i64 ensures result == 1 { 1 }
"""
SECOND = """module consumer.second.leaf;
@id("second.value") fn value()->i64 ensures result == 2 { 2 }
"""
TESTS = """module consumer.tests;
@id("consumer.tests.main") fn main()->i64 ensures result == 0 { 0 }
"""
MANIFEST = """schema = "semaprax.manifest.v1"

[package]
name = "consumer"
version = "0.1.0"

[modules]
entry = "consumer.app"
sources = ["src/app.spx", "src/first.spx", "src/second.spx", "src/tests.spx"]
tests = ["consumer.tests"]

[exports]
web = ["consumer.main"]

[dependencies]
vendor.math = "^1.0.0"

[dependency-sources]
vendor.math = "vendor/math.json"
"""


def command(root, *args):
    return subprocess.run(
        [SPX, *map(str, args)], cwd=root, capture_output=True, timeout=120
    )


def ok(root, *args):
    result = command(root, *args)
    if result.returncode:
        raise AssertionError((args, result.returncode, result.stderr, result.stdout))
    return result.stdout


def provider(root, text):
    path = root / "provider.spx"
    path.write_text(text)
    ok(root, "fmt", path)
    subject = ok(root, "package", "subject", path, "--version", "1.0.0")
    (root / "vendor/math.json").write_bytes(subject)


def fixture(root):
    (root / "src").mkdir()
    (root / "vendor").mkdir()
    for path, text in [
        ("src/app.spx", APP),
        ("src/first.spx", FIRST),
        ("src/second.spx", SECOND),
        ("src/tests.spx", TESTS),
        ("semaprax.toml", MANIFEST),
    ]:
        (root / path).write_text(text)
    provider(root, PROVIDER)
    ok(root, "fmt", ".")
    ok(root, "lock", ".", "--write")


@unittest.skipUnless(
    all(p and Path(p).is_absolute() for p in (SPX, PY, TMPDIR)),
    "absolute SPX, PY with z3, and TMPDIR required",
)
class LockedContracts(unittest.TestCase):
    def test_project_receipt_replay_and_refusals(self):
        with tempfile.TemporaryDirectory(
            prefix="locked-contracts-", dir=TMPDIR
        ) as work:
            root = Path(work).resolve()
            fixture(root)
            receipt = root / "receipt.json"

            def verify(code, *extra):
                out = command(
                    root,
                    "verify",
                    "--contracts",
                    "semaprax.toml",
                    "--solver",
                    PY,
                    "--scratch",
                    root,
                    *extra,
                )
                self.assertEqual(out.returncode, code, (out.stdout, out.stderr))
                if code == 2:
                    self.assertEqual(out.stdout, b"")
                    return None, None
                return out.stdout, json.loads(out.stdout)

            summary_bytes, summary = verify(0)
            self.assertEqual(summary["schema"], "semaprax.project-contract-summary.v1")
            self.assertEqual(summary["status"], "proved")
            self.assertEqual(summary["authority"], "none")
            project = summary["project"]
            self.assertEqual(project["scope"], "scalar_entry")
            self.assertEqual(
                project["lock"],
                json.loads((root / "semaprax.lock").read_bytes())["digest"],
            )
            self.assertEqual(
                {row["id"]: row["module"] for row in project["declarations"]},
                {
                    "first.value": "consumer.first.leaf",
                    "second.value": "consumer.second.leaf",
                    "vendor.math.step": "vendor.math",
                    "consumer.main": "consumer.app",
                },
            )
            self.assertEqual(
                {row[0] for row in summary["functions"]},
                {row["id"] for row in project["declarations"]},
            )
            full, report = verify(0, "--full")
            self.assertEqual(
                report["schema"], "semaprax.project-contract-verification.v1"
            )
            self.assertEqual(report["status"], "proved")
            self.assertEqual(report["project"], project)
            self.assertEqual(report["source"], project["projection"])
            receipt.write_bytes(full)
            replay, _ = verify(0, "--replay", receipt)
            self.assertEqual(replay, summary_bytes)

            lock = root / "semaprax.lock"
            saved = lock.read_bytes()
            lock.write_bytes(saved + b" ")
            verify(2)
            lock.write_bytes(saved)

            if os.name == "posix":
                # Change the lock after a real solver has generated its output.
                wrapper = root / "drift"
                wrapper.write_text(
                    "#!/bin/sh\n"
                    + shlex.quote(PY)
                    + ' "$@" || exit 1\n'
                    + "printf ' ' >> "
                    + shlex.quote(str(lock))
                    + "\n"
                )
                wrapper.chmod(0o700)
                drift = command(
                    root,
                    "verify",
                    "--contracts",
                    "semaprax.toml",
                    "--solver",
                    wrapper,
                    "--scratch",
                    root,
                )
                self.assertEqual(lock.read_bytes(), saved + b" ")
                self.assertEqual((drift.returncode, drift.stdout), (2, b""))
                self.assertIn(b"SPX-J102", drift.stderr)
                lock.write_bytes(saved)

            # A changed provider cannot be verified against the original lock.
            provider(root, PROVIDER.replace("requires x >= 0", "requires x > 0"))
            verify(2)
            ok(root, "lock", ".", "--write")
            verify(2, "--replay", receipt)
            bad, failure = verify(3, "--full")
            self.assertEqual(failure["status"], "refuted")
            rows = failure["analysis"]["functions"]
            caller = next(row for row in rows if row["id"] == "consumer.main")
            witness = next(
                item["replay"]
                for item in caller["obligations"]
                if item["status"] == "refuted"
            )
            self.assertEqual(witness["mode"], "interpreter_trace")
            self.assertEqual(witness["failure"]["function"], "vendor.math.step")
            self.assertEqual(witness["failure"]["phase"], "requires")
            self.assertEqual(witness["status"]["code"], 1)

            receipt.write_bytes(bad)
            _, explained = verify(3, "--replay", receipt, "--explain")
            self.assertTrue(
                any(
                    f["id"] == "consumer.main" and f["phase"] == "requires"
                    for f in explained["failures"]
                )
            )

            # A false postcondition cannot justify the call. A checked overflow
            # must be reported in the helper even if the caller only passes 0.
            for body, phase, domain in [
                ("1", "ensures", "semaprax.contract.v1"),
                (
                    "if x == 9223372036854775807 { x + 1 } else { x }",
                    "body",
                    "semaprax.arithmetic.v1",
                ),
            ]:
                provider(root, PROVIDER.replace("{ x }", "{ " + body + " }"))
                ok(root, "lock", ".", "--write")
                _, refuted = verify(3, "--full")
                helper = next(
                    row
                    for row in refuted["analysis"]["functions"]
                    if row["id"] == "vendor.math.step"
                )
                failed = next(
                    item
                    for item in helper["obligations"]
                    if item["status"] == "refuted"
                )
                self.assertEqual(failed["replay"]["mode"], "interpreter_trace")
                self.assertEqual(failed["replay"]["failure"]["phase"], phase)
                self.assertEqual(failed["replay"]["status"]["domain_id"], domain)
                if phase == "body":
                    self.assertEqual(failed["args"], ["9223372036854775807"])

            # Identically named exports are accepted through distinct aliases above;
            # a duplicate local alias must not silently select either declaration.
            provider(root, PROVIDER)
            app = root / "src/app.spx"
            original_app = app.read_text()
            app.write_text(original_app.replace("as second;", "as first;"))
            duplicate = command(
                root,
                "verify",
                "--contracts",
                "semaprax.toml",
                "--solver",
                PY,
                "--scratch",
                root,
            )
            self.assertNotEqual(duplicate.returncode, 0)
            self.assertEqual(duplicate.stdout, b"")
            app.write_text(original_app)

            # Unsupported expressions fail closed after creating a fresh lock.
            provider(root, PROVIDER.replace("{ x }", "{ i64_from_usize(1usize) }"))
            ok(root, "lock", ".", "--write")
            out = command(
                root,
                "verify",
                "--contracts",
                "semaprax.toml",
                "--solver",
                PY,
                "--scratch",
                root,
            )
            self.assertIn(out.returncode, (2, 4), (out.stdout, out.stderr))
            if out.returncode == 2:
                self.assertEqual(out.stdout, b"")
            else:
                self.assertEqual(json.loads(out.stdout)["status"], "incomplete")


if __name__ == "__main__":
    unittest.main()
