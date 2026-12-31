"""Opt-in regression for authenticated fault target body selectors."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location(
    "fault_target_locked_fixture", HERE.parent / "test-locked-contracts.py"
)
fixture = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(fixture)
SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")
SOLVER = str(Path(sys.executable).absolute())

SOURCE = """module faults;
// UTF-8 before either target: é and { braces }
@id("faults.first") fn first(x: i64) -> i64
    ensures result == x
{ x }
@id("faults.second") fn second(x: i64) -> i64
    ensures result == x
{ x }
@id("faults.main") fn main() -> i64 ensures result == 0 { 0 }
"""


@unittest.skipUnless(
    SPX
    and Path(SPX).is_absolute()
    and TMPDIR
    and Path(TMPDIR).is_absolute()
    and importlib.util.find_spec("z3"),
    "absolute SPX and TMPDIR and local z3 required",
)
class FaultTargets(unittest.TestCase):
    def command(self, root, *args, code=0):
        result = subprocess.run(
            [SPX, *map(str, args)], cwd=root, capture_output=True, timeout=120
        )
        self.assertEqual(result.returncode, code, (result.stdout, result.stderr))
        if code == 2:
            self.assertEqual(result.stdout, b"")
            return None
        return json.loads(result.stdout)

    def targets(self, root, source):
        report = self.command(root, "verify", "--fault-targets", source)
        self.assertEqual(report["schema"], "semaprax.fault-targets.v1")
        self.assertEqual(report["authority"], "none")
        self.assertTrue(report["source"].startswith("sha256:"))
        self.assertTrue(report["revision"])
        return report

    def campaign(self, root, source, selector, target, code=0):
        path = root / "faults.json"
        path.write_text(
            json.dumps(
                {
                    "schema": "semaprax.contract-faults.v1",
                    "source": selector,
                    "faults": [{"name": "bad", "target": target, "body": "{ 0 }"}],
                }
            )
        )
        return self.command(
            root,
            "verify",
            "--contracts",
            source,
            "--solver",
            SOLVER,
            "--scratch",
            root,
            "--faults",
            path,
            "--full",
            code=code,
        )

    def test_equal_bodies_byte_offsets_and_stale_selector(self):
        with tempfile.TemporaryDirectory(prefix="fault-targets-", dir=TMPDIR) as tmp:
            root = Path(tmp).resolve()
            source = root / "input.spx"
            original = SOURCE.encode("utf-8")
            source.write_bytes(original)
            report = self.targets(root, source)
            rows = {row["id"]: row for row in report["targets"]}
            first, second = rows["faults.first"], rows["faults.second"]
            for row in (first, second):
                self.assertEqual(original[row["start"] : row["end"]], b"{ x }")
            self.assertLess(first["end"], second["start"])
            result = self.campaign(root, source, report["source"], "faults.second")
            self.assertEqual(result["faults"]["trials"][0]["status"], "rejected")
            trial = result["faults"]["trials"][0]
            self.assertEqual(trial["root"], "faults.second")
            self.assertEqual(
                trial["obligation"]["replay"]["failure"]["function"], "faults.second"
            )
            self.assertIn("faults.first", result["faults"]["uncovered"])
            self.assertEqual(source.read_bytes(), original)
            changed = original.replace(b"{ x }", b"{  x }", 1)
            source.write_bytes(changed)
            self.campaign(root, source, report["source"], "faults.second", code=2)
            self.assertEqual(source.read_bytes(), changed)

    def test_target_span_ignores_braces_in_strings(self):
        with tempfile.TemporaryDirectory(dir=TMPDIR) as tmp:
            root = Path(tmp).resolve()
            source = root / "input.spx"
            body = '{ let label = "é } { x }"; string_len(label) }'
            text = 'module text;\n@id("text.main") fn main()->i64 ' + body + "\n"
            source.write_text(text)
            (span,) = self.targets(root, source)["targets"]
            self.assertEqual(
                source.read_bytes()[span["start"] : span["end"]], body.encode()
            )

    def test_locked_provider_alias(self):
        with tempfile.TemporaryDirectory(
            prefix="fault-target-project-", dir=TMPDIR
        ) as tmp:
            root = Path(tmp).resolve()
            app = fixture.APP.replace("as step;", "as chosen;").replace(
                "step(0)", "chosen(0)"
            )
            fixture.fixture(root, app=app)
            project = root / "semaprax.toml"
            projection = self.command(root, "verify", "--contract-source", project)
            text = projection["source"].encode("utf-8")
            report = self.targets(root, project)
            self.assertIn("project", report)
            row = next(r for r in report["targets"] if r["id"] == "vendor.math.step")
            self.assertEqual(text[row["start"] : row["end"]].strip(), b"{\n    x\n}")
            before = {
                p: p.read_bytes()
                for p in (
                    project,
                    root / "semaprax.lock",
                    root / "provider.spx",
                    root / "vendor/math.json",
                    root / "src/app.spx",
                )
            }
            result = self.campaign(root, project, report["source"], "vendor.math.step")
            self.assertEqual(result["faults"]["trials"][0]["status"], "rejected")
            for path, data in before.items():
                self.assertEqual(path.read_bytes(), data)


if __name__ == "__main__":
    unittest.main()
