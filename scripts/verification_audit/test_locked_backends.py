"""Opt-in project-locked generic exercise across interpreter, native and Wasm."""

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
    "locked_contracts_fixture", HERE.parent / "test-locked-contracts.py"
)
fixture = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(fixture)
SPX = os.environ.get("SPX", "")
CLANG = os.environ.get("CLANG", "")
NODE = os.environ.get("NODE", "")
PY = os.environ.get("PY", "")
TMPDIR = os.environ.get("TMPDIR", "")
GENERIC = """module vendor.math;
@id("vendor.math.keep") fn keep<T>(x:T)->T ensures result == x { x }
@id("vendor.math.main") fn main()->i64 ensures result == 0 { 0 }
"""
OTHER = """module vendor.other;
@id("vendor.other.keep") fn keep(x:i64)->i64 ensures result == 42 { 42 }
@id("vendor.other.main") fn main()->i64 ensures result == 0 { 0 }
"""
APP = """module consumer.app;
use function @id("vendor.math.keep") from vendor.math as generic_keep;
use function @id("vendor.other.keep") from vendor.other as other_keep;
@id("consumer.main") fn main()->i64 ensures result == 42 {
    other_keep(generic_keep<i64>(42))
}
"""


@unittest.skipUnless(
    all(p and Path(p).is_absolute() for p in (SPX, CLANG, NODE, PY, TMPDIR)),
    "absolute SPX, CLANG, NODE, PY with z3, and TMPDIR required",
)
class LockedBackends(unittest.TestCase):
    def test_project_generic_instance_uses_exact_locked_closure(self):
        with tempfile.TemporaryDirectory(prefix="locked-backends-", dir=TMPDIR) as work:
            root = Path(work).resolve()
            fixture.fixture(root)
            fixture.provider(root, GENERIC)
            (root / "src/app.spx").write_text(APP)
            other_source = root / "other.spx"
            other_source.write_text(OTHER)
            fixture.ok(root, "fmt", other_source)
            other = fixture.ok(
                root, "package", "subject", other_source, "--version", "1.0.0"
            )
            other_path = root / "vendor/other.json"
            other_path.write_bytes(other)
            manifest = root / "semaprax.toml"
            text = (
                manifest.read_text()
                .replace(
                    'vendor.math = "^1.0.0"',
                    'vendor.math = "^1.0.0"\nvendor.other = "^1.0.0"',
                )
                .replace(
                    'vendor.math = "vendor/math.json"',
                    'vendor.math = "vendor/math.json"\nvendor.other = "vendor/other.json"',
                )
            )
            manifest.write_text(text)
            fixture.ok(root, "fmt", ".")
            fixture.ok(root, "lock", ".", "--write")
            proof = subprocess.run(
                [
                    SPX,
                    "verify",
                    "--contracts",
                    str(manifest),
                    "--exercise",
                    "--full",
                    "--solver",
                    PY,
                    "--scratch",
                    str(root),
                ],
                cwd=root,
                capture_output=True,
                timeout=120,
            )
            self.assertEqual(proof.returncode, 0, (proof.stdout, proof.stderr))
            report = json.loads(proof.stdout)
            receipt = root / "receipt.json"
            receipt.write_bytes(proof.stdout)
            projection = json.loads(
                fixture.ok(root, "verify", "--contract-source", manifest)
            )
            self.assertEqual(projection["schema"], "semaprax.contract-source.v1")
            self.assertEqual(projection["authority"], "none")
            self.assertEqual(projection["project"], report["project"])
            self.assertEqual(
                {s["name"] for s in projection["project"]["subjects"]},
                {"vendor.math", "vendor.other"},
            )
            rows = report["project"]["instances"]
            instance = next(
                r
                for r in rows
                if r["template"] == "vendor.math.keep"
                and r["type_arguments"] == ["i64"]
            )
            execution_id = instance["id"]
            exercised = {r["id"] for r in report["exercise"]["functions"]}
            self.assertIn(execution_id, exercised)
            self.assertIn("vendor.other.keep", exercised)
            for id in ("vendor.math.main", "vendor.other.main", "consumer.tests.main"):
                self.assertNotIn(id, exercised)

            def audit():
                return subprocess.run(
                    [
                        sys.executable,
                        "-IB",
                        str(HERE / "exercise_backends.py"),
                        "--compiler",
                        SPX,
                        "--source",
                        str(manifest),
                        "--scratch",
                        str(root),
                        "--clang",
                        CLANG,
                        "--node",
                        NODE,
                        "--solver",
                        PY,
                        "--receipt",
                        str(receipt),
                        "--function",
                        execution_id,
                        "--case",
                        "0",
                        "--execute",
                    ],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )

            out = audit()
            self.assertEqual(out.returncode, 0, (out.stdout, out.stderr))
            result = json.loads(out.stdout)
            self.assertEqual(result["status"], "agreed_return")
            self.assertEqual(result["project"], report["project"])
            self.assertEqual(result["function"], execution_id)
            self.assertEqual(result["args"], ["0"])
            self.assertEqual(result["expected"], "0")
            for lane in result["lanes"].values():
                self.assertEqual(lane["outcome"], {"returned": "0"})
            lock = root / "semaprax.lock"
            saved = lock.read_bytes()
            lock.write_bytes(b"{}")
            denied = audit()
            self.assertEqual((denied.returncode, denied.stdout), (2, b""))
            lock.write_bytes(saved)
            other_source.write_text(OTHER.replace("42", "41"))
            fixture.ok(root, "fmt", other_source)
            other_path.write_bytes(
                fixture.ok(
                    root, "package", "subject", other_source, "--version", "1.0.0"
                )
            )
            denied = audit()
            self.assertEqual((denied.returncode, denied.stdout), (2, b""))


if __name__ == "__main__":
    unittest.main()
