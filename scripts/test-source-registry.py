#!/usr/bin/env python3
"""Opt-in end-to-end immutable local source registry workflow."""

import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")
PROVIDER = """module vendor.math;
@id("vendor.math.value") fn value()->i64 { 42 }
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
        str(p.relative_to(root)): p.read_bytes() for p in root.rglob("*") if p.is_file()
    }


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and TMPDIR and Path(TMPDIR).is_absolute(),
    "absolute SPX and TMPDIR required",
)
class SourceRegistry(unittest.TestCase):
    def test_local_catalog_install_and_offline_replay(self):
        with tempfile.TemporaryDirectory(prefix="source-registry-", dir=TMPDIR) as work:
            root = Path(work).resolve()
            consumer = root / "consumer"
            (consumer / "src").mkdir(parents=True)
            (consumer / "semaprax.toml").write_text(MANIFEST)
            (consumer / "src/app.spx").write_text(APP)
            (consumer / "src/tests.spx").write_text(TESTS)
            provider = root / "provider.spx"
            provider.write_text(PROVIDER)

            def run(*args, cwd=root, success=True):
                out = subprocess.run(
                    [SPX, *map(str, args)], cwd=cwd, capture_output=True, timeout=120
                )
                if success:
                    self.assertEqual(out.returncode, 0, (args, out.stdout, out.stderr))
                else:
                    self.assertNotEqual(
                        out.returncode, 0, (args, out.stdout, out.stderr)
                    )
                    self.assertEqual(out.stdout, b"")
                return out

            run("fmt", provider)
            run("fmt", consumer / "src/app.spx")
            run("fmt", consumer / "src/tests.spx")
            original = inventory(consumer)
            subject = root / "subject.json"
            subject.write_bytes(
                run("package", "subject", provider, "--version", "1.0.0").stdout
            )
            newer = root / "newer.json"
            newer.write_bytes(
                run("package", "subject", provider, "--version", "1.1.0").stdout
            )
            registry = root / "registry"
            catalog = json.loads(
                run(
                    "package",
                    "catalog",
                    "--out",
                    registry,
                    "--issued",
                    "1000",
                    "--expires",
                    "2000",
                    newer,
                    subject,
                ).stdout
            )
            pin = catalog["pin"]
            self.assertEqual(
                pin,
                "sha256:"
                + hashlib.sha256((registry / "index.json").read_bytes()).hexdigest(),
            )
            # Selecting an exact root never fetches other versions.
            (
                registry / (hashlib.sha256(newer.read_bytes()).hexdigest() + ".json")
            ).unlink()
            duplicate = root / "duplicate"
            run(
                "package",
                "catalog",
                "--out",
                duplicate,
                "--issued",
                "1000",
                "--expires",
                "2000",
                subject,
                subject,
                success=False,
            )
            self.assertFalse(duplicate.exists())
            object_name = hashlib.sha256(subject.read_bytes()).hexdigest() + ".json"
            objects = list(registry.rglob(object_name))
            self.assertEqual(len(objects), 1)
            self.assertEqual(objects[0].read_bytes(), subject.read_bytes())
            common = ("--directory", registry, "--pin", pin, "--at", "1500")
            found = json.loads(run("package", "search", "vendor", *common).stdout)
            self.assertTrue(
                any(
                    row["package"] == "vendor.math" and row["version"] == "1.0.0"
                    for row in found["packages"]
                )
            )

            run(
                "package",
                "search",
                "vendor",
                "--directory",
                registry,
                "--pin",
                "sha256:" + "0" * 64,
                "--at",
                "1500",
                success=False,
            )
            for now in ("999", "2000", "2001"):
                run(
                    "package",
                    "search",
                    "vendor",
                    "--directory",
                    registry,
                    "--pin",
                    pin,
                    "--at",
                    now,
                    success=False,
                )
            denied = root / "no-network"
            run(
                "package",
                "install",
                consumer,
                "vendor.math@1.0.0",
                "--out",
                denied,
                "--registry",
                "https://example.invalid",
                "--pin",
                pin,
                "--at",
                "1500",
                success=False,
            )
            self.assertFalse(denied.exists())
            # Even a trusted catalog cannot invent a dependency edge.
            forged = root / "mislabelled"
            shutil.copytree(registry, forged)
            forged_index = forged / "index.json"
            index = json.loads(forged_index.read_bytes())
            index["packages"][0]["requires"] = ["vendor.extra"]
            forged_index.write_bytes(json.dumps(index, separators=(",", ":")).encode())
            approved = "sha256:" + hashlib.sha256(forged_index.read_bytes()).hexdigest()
            refused = run(
                "package",
                "install",
                consumer,
                "vendor.math@1.0.0",
                "--out",
                denied,
                "--directory",
                forged,
                "--pin",
                approved,
                "--at",
                "1500",
                success=False,
            )
            self.assertIn(
                b"SPX-J126: catalog coordinate or dependency metadata differs",
                refused.stderr,
            )
            self.assertFalse(denied.exists())
            conflict = root / "conflict"
            shutil.copytree(consumer, conflict)
            (conflict / "semaprax.toml").write_text(
                MANIFEST.replace("^1.0.0", "^2.0.0")
            )
            run(
                "package",
                "install",
                conflict,
                "vendor.math@1.0.0",
                "--out",
                denied,
                *common,
                success=False,
            )
            self.assertFalse(denied.exists())

            # A fresh project can also start without any dependency rows.
            fresh = root / "fresh"
            shutil.copytree(consumer, fresh)
            (fresh / "semaprax.toml").write_text(
                MANIFEST.split("\n[dependencies]")[0]
                + '\n[targets]\nmatrix = ["native64", "wasm32"]\n'
            )
            added = root / "added"
            added_receipt = json.loads(
                run(
                    "package",
                    "install",
                    fresh,
                    "vendor.math@1.0.0",
                    "--out",
                    added,
                    *common,
                ).stdout
            )
            self.assertIn(
                'vendor.math = "=1.0.0"', (added / "semaprax.toml").read_text()
            )
            self.assertEqual(added_receipt["packages"][0]["version"], "1.0.0")
            self.assertEqual(added_receipt["pin"], pin)
            self.assertEqual(
                added_receipt["lock"],
                "sha256:"
                + hashlib.sha256((added / "semaprax.lock").read_bytes()).hexdigest(),
            )

            first, second = root / "installed-one", root / "installed-two"
            run(
                "package",
                "install",
                consumer,
                "vendor.math@1.0.0",
                "--out",
                first,
                *common,
            )
            run(
                "package",
                "install",
                consumer,
                "vendor.math@1.0.0",
                "--out",
                second,
                *common,
            )
            self.assertEqual(inventory(consumer), original)
            self.assertEqual(
                (first / "semaprax.lock").read_bytes(),
                (second / "semaprax.lock").read_bytes(),
            )
            before = inventory(first)
            run(
                "package",
                "install",
                consumer,
                "vendor.math@1.0.0",
                "--out",
                first,
                *common,
                success=False,
            )
            self.assertEqual(inventory(first), before)
            if os.environ.get("OPENSSL"):
                sys.path.insert(0, str(Path(__file__).resolve().parent))
                self.addCleanup(sys.path.pop, 0)
                from source_registry_tls import check_tls

                check_tls(self, run, root, registry, pin, consumer, subject)
                self.assertEqual(inventory(first), before)

            objects[0].unlink()
            objects[0].symlink_to(subject)
            run(
                "package",
                "install",
                consumer,
                "vendor.math@1.0.0",
                "--out",
                denied,
                *common,
                success=False,
            )
            self.assertFalse(denied.exists())
            objects[0].unlink()
            objects[0].write_bytes(subject.read_bytes()[:-1] + b" ")
            run(
                "package",
                "install",
                consumer,
                "vendor.math@1.0.0",
                "--out",
                denied,
                *common,
                success=False,
            )
            self.assertFalse(denied.exists())
            self.assertEqual(inventory(consumer), original)
            self.assertFalse(list(root.glob(".semaprax-stage-*")))
            shutil.rmtree(registry)
            run("check", first)
            run("lock", first, "--verify")
            self.assertEqual(run("run", first).stdout, b"42\n")
            run("build", first, "--target", "web", "-o", root / "web")
            self.assertTrue((root / "web/app.wasm").is_file())


if __name__ == "__main__":
    unittest.main()
