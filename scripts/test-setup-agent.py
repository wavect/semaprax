#!/usr/bin/env python3
"""Opt-in setup-agent CLI tests against a real checked local project."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")
MANIFEST = """schema = "semaprax.manifest.v1"

[package]
name = "demo"
version = "0.1.0"

[modules]
entry = "demo.app"
sources = ["src/app.spx", "src/tests.spx"]
tests = ["demo.tests"]

[exports]
web = ["demo.answer"]
"""
APP = """module demo.app;
@id("demo.answer") fn answer() -> i64 { 42 }
@id("demo.main") fn main() -> i64 { answer() }
"""
TESTS = """module demo.tests;
@id("demo.tests.main") fn main() -> i64 { 0 }
"""


def project(root):
    (root / "src").mkdir()
    (root / "semaprax.toml").write_text(MANIFEST)
    (root / "src/app.spx").write_text(APP)
    (root / "src/tests.spx").write_text(TESTS)
    result = subprocess.run(
        [SPX, "fmt", "."], cwd=root, capture_output=True, timeout=120
    )
    if result.returncode:
        raise AssertionError((result.stdout, result.stderr))


def setup(root, action, client, *, compiler=SPX):
    args = [
        sys.executable,
        "-IB",
        str(HERE / "setup-agent.py"),
        action,
        "--project",
        str(root),
        "--client",
        client,
    ]
    if action != "uninstall":
        args += ["--compiler", compiler, "--id", "demo.answer"]
    return subprocess.run(args, cwd=root, capture_output=True, timeout=120)


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and TMPDIR and Path(TMPDIR).is_absolute(),
    "absolute SPX and TMPDIR required",
)
class SetupAgent(unittest.TestCase):
    def test_install_inspect_drift_and_safe_uninstall(self):
        for client, directory in [("codex", ".agents"), ("claude", ".claude")]:
            with (
                self.subTest(client=client),
                tempfile.TemporaryDirectory(prefix="setup-agent-", dir=TMPDIR) as work,
            ):
                root = Path(work).resolve()
                project(root)
                other = (
                    root
                    / (".claude" if client == "codex" else ".agents")
                    / "skills"
                    / "other"
                )
                other.mkdir(parents=True)
                sentinel = other / "SKILL.md"
                sentinel.write_text("unrelated settings\n")
                managed = root / directory / "skills/semaprax"
                installed = setup(root, "install", client)
                self.assertEqual(
                    installed.returncode, 0, (installed.stdout, installed.stderr)
                )
                self.assertEqual(json.loads(installed.stdout)["root_id"], "demo.answer")
                skill, guide = managed / "SKILL.md", managed / "GUIDE.md"
                self.assertTrue(skill.is_file() and guide.is_file())
                snapshot = {p.name: p.read_bytes() for p in (skill, guide)}
                inspected = setup(root, "inspect", client)
                self.assertEqual(
                    inspected.returncode, 0, (inspected.stdout, inspected.stderr)
                )
                inspection = json.loads(inspected.stdout)
                self.assertEqual(inspection["root_id"], "demo.answer")
                self.assertEqual(
                    inspection["context"]["target"][0], inspection["root_id"]
                )
                self.assertEqual(inspection["context"]["target"][2], "src/app.spx")
                self.assertEqual(
                    {p.name: p.read_bytes() for p in (skill, guide)}, snapshot
                )

                bad = subprocess.run(
                    [
                        sys.executable,
                        "-IB",
                        str(HERE / "setup-agent.py"),
                        "inspect",
                        "--project",
                        str(root),
                        "--client",
                        client,
                        "--compiler",
                        SPX,
                        "--id",
                        "demo.missing",
                    ],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual((bad.returncode, bad.stdout), (2, b""))
                app = root / "src/app.spx"
                original = app.read_bytes()
                app.write_text(
                    'module demo.app; @id("demo.main") fn main() -> i64 { missing }\n'
                )
                bad = setup(root, "inspect", client)
                self.assertEqual((bad.returncode, bad.stdout), (2, b""))
                self.assertEqual(
                    {p.name: p.read_bytes() for p in (skill, guide)}, snapshot
                )
                app.write_bytes(original)
                repaired = setup(root, "inspect", client)
                self.assertEqual(repaired.returncode, 0, repaired.stderr)
                self.assertEqual(json.loads(repaired.stdout)["root_id"], "demo.answer")

                duplicate = setup(root, "install", client)
                self.assertEqual((duplicate.returncode, duplicate.stdout), (2, b""))
                self.assertEqual(
                    {p.name: p.read_bytes() for p in (skill, guide)}, snapshot
                )
                self.assertEqual(sentinel.read_text(), "unrelated settings\n")
                removed = setup(root, "uninstall", client)
                self.assertEqual(
                    removed.returncode, 0, (removed.stdout, removed.stderr)
                )
                self.assertFalse(skill.exists())
                self.assertFalse(guide.exists())
                self.assertEqual(sentinel.read_text(), "unrelated settings\n")

                again = setup(root, "install", client)
                self.assertEqual(again.returncode, 0, again.stderr)
                skill.write_text("user edited this file\n")
                changed = setup(root, "uninstall", client)
                self.assertEqual((changed.returncode, changed.stdout), (2, b""))
                self.assertEqual(guide.read_bytes(), snapshot["GUIDE.md"])
                self.assertEqual(skill.read_text(), "user edited this file\n")
                self.assertEqual(sentinel.read_text(), "unrelated settings\n")

    def test_mismatch_refused_before_skill_creation(self):
        with tempfile.TemporaryDirectory(
            prefix="setup-agent-version-", dir=TMPDIR
        ) as work:
            root = Path(work).resolve()
            project(root)
            wrong = root / "another compiler"
            wrong.write_text("""#!/bin/sh
if [ "$1" != version ]; then touch ran-context; exit 1; fi
echo '{"schema":"semaprax.version.v1","version":"0.0.0"}'
""")
            wrong.chmod(0o700)
            refused = setup(root, "install", "codex", compiler=wrong)
            self.assertEqual((refused.returncode, refused.stdout), (2, b""))
            self.assertIn(b"Select the SEMAPRAX", refused.stderr)
            self.assertFalse((root / ".agents").exists())
            self.assertFalse((root / "ran-context").exists())

    def test_symlinked_destination_is_refused_without_writes(self):
        for client, directory in [("codex", ".agents"), ("claude", ".claude")]:
            with (
                self.subTest(client=client),
                tempfile.TemporaryDirectory(
                    prefix="setup-agent-link-", dir=TMPDIR
                ) as work,
            ):
                root = Path(work).resolve()
                project(root)
                target = root / "outside"
                target.mkdir()
                sentinel = target / "sentinel"
                sentinel.write_text("untouched")
                skills = root / directory / "skills"
                skills.mkdir(parents=True)
                (skills / "semaprax").symlink_to(target, target_is_directory=True)
                refused = setup(root, "install", client)
                self.assertEqual((refused.returncode, refused.stdout), (2, b""))
                self.assertEqual([p.name for p in target.iterdir()], ["sentinel"])
                self.assertEqual(sentinel.read_text(), "untouched")


if __name__ == "__main__":
    unittest.main()
