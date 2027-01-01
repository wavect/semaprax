#!/usr/bin/env python3
"""Opt-in CLI checks for safe, precise manifest diagnostics."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")
VALID = """schema = "semaprax.manifest.v1"

[package]
name = "demo"
version = "0.1.0"

[modules]
entry = "demo.app"
sources = ["src/app.spx", "src/tests.spx"]
tests = ["demo.tests"]

[exports]
web = ["demo.value"]
"""
SOURCE = 'module demo.app; @id("demo.value") fn value() -> i64 { 0 } @id("demo.main") fn main() -> i64 { value() }\n'


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and TMPDIR and Path(TMPDIR).is_absolute(),
    "absolute SPX and TMPDIR required",
)
class ManifestLocations(unittest.TestCase):
    def test_selected_manifest_locations_and_private_values(self):
        with tempfile.TemporaryDirectory(dir=TMPDIR) as tmp:
            root = Path(tmp)
            (root / "src").mkdir()
            (root / "src/app.spx").write_text(SOURCE, encoding="utf-8")
            (root / "sibling").mkdir()
            (root / "sibling/semaprax.toml").write_text(VALID, encoding="utf-8")
            (root / "sibling/src").mkdir()
            (root / "sibling/src/app.spx").write_text(SOURCE, encoding="utf-8")
            for project in (root, root / "sibling"):
                (project / "src/tests.spx").write_text(
                    'module demo.tests; @id("demo.tests.main") fn main() -> i64 { 0 }\n'
                )
            sibling_root = root / "sibling"
            subprocess.run(
                [SPX, "fmt", sibling_root], cwd=root, capture_output=True, check=True
            )
            canonical = (sibling_root / "src/app.spx").read_bytes()
            manifest = root / "semaprax.toml"

            def check(path, machine=False):
                result = subprocess.run(
                    [SPX, "check", path, *(["--json"] if machine else [])],
                    cwd=root,
                    capture_output=True,
                    timeout=60,
                )
                self.assertEqual(result.returncode, 1, (result.stdout, result.stderr))
                self.assertEqual(result.stderr if machine else result.stdout, b"")
                text = (result.stdout if machine else result.stderr).decode("utf-8")
                self.assertNotIn(str(root), text)
                self.assertNotIn("private-value-é", text)
                return (
                    [json.loads(line) for line in text.splitlines()]
                    if machine
                    else text
                )

            # UTF-8 before the duplicate makes byte offsets differ from character offsets.
            duplicate = VALID.replace(
                'name = "demo"', 'name = "private-value-é"\nname = "other"'
            )
            manifest.write_text(duplicate, encoding="utf-8")
            human = check("semaprax.toml")
            self.assertIn("SPX-J100", human)
            self.assertIn("semaprax.toml:5:1", human)
            rows = check("semaprax.toml", True)
            row = next(item for item in rows if item["code"] == "SPX-J100")
            self.assertEqual(row["path"], "semaprax.toml")
            self.assertEqual(
                (row["location"]["line"], row["location"]["column"]), (5, 1)
            )
            self.assertEqual(
                row["location"]["start"],
                len(duplicate[: duplicate.index('name = "other"')].encode()),
            )
            self.assertTrue(
                any(x["line"] == 4 and x["column"] == 1 for x in row["related"])
            )

            for line, at in [
                ('token = "private-value-é"', 2),
                ("[private-value-é]", 2),
                ('[package]\nname="private-value-é"', 3),
            ]:
                manifest.write_text(VALID.splitlines()[0] + "\n" + line + "\n")
                self.assertIn(f"semaprax.toml:{at}:1", check(root))
                self.assertEqual(check(root, True)[0]["location"]["line"], at)

            provider = root / "provider"
            provider.mkdir()
            malformed = VALID + '\n[dependencies]\nacme.math = "^private-value-é"\n'
            (provider / "semaprax.toml").write_text(malformed)
            self.assertIn("semaprax.toml:16:1", check(provider))
            self.assertEqual(check(provider, True)[0]["location"]["line"], 16)
            self.assertEqual((provider / "semaprax.toml").read_text(), malformed)
            manifest.write_text(VALID + "\n[package]\n")
            duplicate_table = check(root, True)[0]
            self.assertEqual(duplicate_table["location"]["line"], 15)
            self.assertEqual(duplicate_table["related"][0]["line"], 3)

            # Duplicate dependency declaration is located even when a sibling project is valid.
            dependencies = (
                VALID + '\n[dependencies]\nacme.math = "^1.0.0"\nacme.math = "^2.0.0"\n'
            )
            manifest.write_text(dependencies, encoding="utf-8")
            rows = check("semaprax.toml", True)
            row = next(item for item in rows if item["code"] == "SPX-J100")
            self.assertEqual(row["location"]["line"], 17)
            self.assertTrue(any(x["line"] == 16 for x in row["related"]))
            self.assertIn("semaprax.toml:17:1", check("semaprax.toml"))
            self.assertEqual(manifest.read_text(encoding="utf-8"), dependencies)
            self.assertEqual((root / "src/app.spx").read_text(encoding="utf-8"), SOURCE)

            (root / "missing").mkdir()
            self.assertIn("SPX-J102", check("missing"))
            self.assertEqual(check("missing", True)[0]["code"], "SPX-J102")
            sibling = subprocess.run(
                [SPX, "check", "sibling"], cwd=root, capture_output=True, timeout=60
            )
            self.assertEqual(sibling.returncode, 0, sibling.stderr)
            self.assertEqual((root / "sibling/src/app.spx").read_bytes(), canonical)
            self.assertEqual(
                (root / "sibling/semaprax.toml").read_text(encoding="utf-8"), VALID
            )


if __name__ == "__main__":
    unittest.main()
