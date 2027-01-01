#!/usr/bin/env python3
"""Opt-in comparison of profiled Project target explanations with real builds.

Needs absolute SPX and TMPDIR. CLANG defaults to /usr/bin/clang. Published
outputs are inspected and never run.
"""

import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")
CLANG = os.environ.get("CLANG", "/usr/bin/clang")
EXAMPLES = Path(__file__).resolve().parent.parent / "examples"
NATIVE_ONLY = '\n[targets]\nmatrix = ["native64"]\n'


def files(root):
    return {
        str(path.relative_to(root)): path.read_bytes() if path.is_file() else None
        for path in root.rglob("*")
    }


@unittest.skipUnless(
    os.name == "posix"
    and SPX
    and Path(SPX).is_absolute()
    and TMPDIR
    and Path(TMPDIR).is_absolute(),
    "Unix and absolute SPX and TMPDIR required",
)
class ProfileAdmission(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="profile-admission-", dir=TMPDIR)
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()

    def project(self, example):
        shutil.copytree(EXAMPLES / example, self.root / "project")
        return self.root / "project"

    def spx(self, *args, status, clang=CLANG):
        out = subprocess.run(
            [SPX, *args],
            cwd=self.root,
            env=dict(os.environ, CLANG=clang),
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=300,
        )
        self.assertEqual(out.returncode, status, (args, out.stdout, out.stderr))
        self.assertEqual(out.stderr, b"", args)
        return out.stdout

    def ask(self, target, *flags, status):
        """One explanation, asked twice without a usable compiler."""
        args = ("check", "project", "--targets", "--target", target, "--explain")
        before = files(self.root)
        first, second = (
            self.spx(*args, *flags, status=status, clang="/nonexistent/clang")
            for _ in range(2)
        )
        self.assertEqual(first, second)
        self.assertEqual(files(self.root), before)
        return json.loads(first)

    def explain(self, target, profile, *flags, status):
        report = self.ask(target, *flags, status=status)
        checked = json.loads(self.spx("check", "project", "--json", status=0))
        self.assertEqual(report["schema"], "semaprax.profile-admission.v1")
        self.assertEqual(report["decision"], "blocked" if status else "admitted")
        self.assertEqual(report["revision"], checked["revision"])
        self.assertEqual(report["target"], "web" if target == "wasm" else target)
        self.assertEqual(report["profile"], profile)
        for name in ("external_tools", "host"):
            value = report[name]
            observed = value["status"] if isinstance(value, dict) else value
            self.assertEqual(observed, "unobserved", name)
        return report

    def build(self, target, status):
        args = ("build", "project", "--target", target, "-o", "out", "--json")
        result = json.loads(self.spx(*args, status=status))
        output = self.root / "out"
        self.assertEqual(output.exists(), status == 0)
        return result, output

    def admitted(self, report, entry):
        self.assertEqual(report["entry"], entry)
        self.assertEqual(report["manifest"], {"admitted": True, "code": None})
        self.assertEqual(report["source"]["status"], "admitted")

    def test_native_command(self):
        self.project("source-command-project")
        entry = "decimal.command.main"
        report = self.explain("native", "source-command.v1", status=0)
        self.admitted(report, entry)
        self.assertEqual(self.ask("native", "--entry", entry, status=0), report)
        for flags, code in (
            (("--entry", "missing.entry"), "SPX-G404"),
            (("--max-bytes", "1"), "SPX-G004"),
        ):
            self.assertEqual(self.ask("native", *flags, status=1)["code"], code)
        _, output = self.build("native", 0)
        self.assertTrue(output.is_file() and os.access(output, os.X_OK))

    def test_web_manifest_refusal_and_repair(self):
        manifest = self.project("json-integer") / "semaprax.toml"
        original = manifest.read_text()
        manifest.write_text(original + NATIVE_ONLY)
        refused = self.explain("web", "useful-data.v1", status=1)
        self.assertEqual(refused["manifest"], {"admitted": False, "code": "SPX-J122"})
        self.assertEqual(self.build("web", 1)[0]["code"], "SPX-J122")

        manifest.write_text(original)
        repaired = self.explain("web", "useful-data.v1", status=0)
        self.admitted(repaired, "json.exact.read_document")
        self.assertNotEqual(repaired["revision"], refused["revision"])
        self.assertEqual(
            self.ask("web", "--revision", refused["revision"], status=1)["code"],
            "SPX-G527",
        )
        self.assertEqual(
            self.ask("wasm", "--revision", repaired["revision"], status=0), repaired
        )
        _, output = self.build("web", 0)
        self.assertTrue((output / "app.wasm").read_bytes().startswith(b"\0asm"))

    def test_profile_without_a_native_emitter(self):
        # `main` is pure. Only the profile refuses this target.
        self.project("ri13-m3-local-http/project")
        report = self.explain("native", "source-local-future.v1", status=1)
        self.assertEqual(report["manifest"], {"admitted": True, "code": None})
        self.assertEqual(report["source"]["status"], "blocked")
        self.assertEqual(report["source"]["code"], "SPX-B116")
        self.assertEqual(self.build("native", 1)[0]["code"], "SPX-B116")


if __name__ == "__main__":
    unittest.main()
