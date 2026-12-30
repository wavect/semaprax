"""Opt-in live Web and mobile replay using trusted local tools."""

import hashlib
import importlib.util
import json
import os
import shlex
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import verify_exports as exports

HERE = Path(__file__).resolve().parent
SPX = os.getenv("SPX")
GENERATOR = os.getenv("MOBILE_BINDINGS")
SOURCE = """module demo;

@id("demo.permit")
fn allowed(enabled: bool, value: i64) -> bool
    ensures result == (enabled && value > 0)
{
    enabled && value > 0
}

@id("demo.main")
fn main() -> i64
    ensures result == 0
{
    0
}
"""


@unittest.skipUnless(
    SPX and GENERATOR and importlib.util.find_spec("z3"),
    "SPX, MOBILE_BINDINGS and Z3 required",
)
class LiveExports(unittest.TestCase):
    def prepare(self, text):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        d = Path(work.name).resolve()
        src, web, mobile = d / "input.spx", d / "web", d / "generated"
        root = "demo.permit"
        src.write_text(text)
        for cmd in (
            [GENERATOR, "generate", src, mobile, root],
            [SPX, "build", src, "--target", "web", "--export", root, "-o", web],
        ):
            subprocess.run(cmd, check=True, cwd=d, capture_output=True, timeout=60)

        def run(*extra, refusal=None):
            p = subprocess.run(
                [
                    sys.executable,
                    "-IB",
                    HERE / "verify_exports.py",
                    "--compiler",
                    SPX,
                    "--generator",
                    GENERATOR,
                    "--source",
                    src,
                    "--web",
                    web,
                    "--mobile",
                    mobile,
                    "--export",
                    root,
                    "--scratch",
                    d,
                    *extra,
                ],
                cwd=d,
                capture_output=True,
                timeout=90,
            )
            if refusal:
                self.assertEqual(p.returncode, 2, p.stderr)
                self.assertEqual(p.stdout, b"")
                self.assertIn(refusal, p.stderr)
            else:
                self.assertEqual(p.returncode, 0, p.stderr)
            return p.stdout

        return run, d, src, web, mobile

    def test_mobile_web_agreement_and_drift(self):
        run, d, src, web, mobile = self.prepare(SOURCE)
        receipt = d / "proof.json"
        raw = run()
        receipt.write_bytes(raw)
        full = json.loads(raw)
        verdict = run("--verify", receipt, "--verdict")
        self.assertLessEqual(len(verdict), 512)
        self.assertEqual(
            json.loads(verdict)["full"], "sha256:" + hashlib.sha256(raw).hexdigest()
        )
        descriptor = full["description"]
        self.assertEqual(
            descriptor["functions"],
            [dict(stable_id="demo.permit", parameters=["bool", "i64"], result="bool")],
        )
        self.assertEqual(descriptor["wasm"], full["web"]["app.wasm"])
        manifest = web / exports.MANIFEST
        original = json.loads(manifest.read_bytes())
        for field in ("wasm", "revision", "source"):
            with self.assertRaisesRegex(ValueError, "different source"):
                exports.agreement(
                    full["proof"],
                    {**descriptor, field: "changed"},
                    original,
                    full["web"],
                    "demo.permit",
                )
        with self.assertRaisesRegex(ValueError, "Web projection"):
            exports.agreement(
                full["proof"],
                descriptor,
                dict(original, scalar_abi={}),
                full["web"],
                "demo.permit",
            )
        receipt.write_bytes(raw + b"\n")
        run("--verify", receipt, "--verdict", refusal=b"stale receipt")
        src.write_text(SOURCE + "\n")
        run(refusal=b"mobile generation")
        src.write_text(SOURCE)
        java = mobile / "jni.c"
        jni = java.read_bytes()
        java.write_bytes(jni + b"\n")
        run(refusal=b"mobile generation")
        java.write_bytes(jni)
        shadow = mobile / "extra"
        shadow.symlink_to(java)
        run(refusal=b"unexpected artifact")
        shadow.unlink()
        js = web / "semaprax.bindings.js"
        js.write_bytes(js.read_bytes() + b"\n// changed\n")
        entry = next(row for row in original["artifacts"] if row["path"] == js.name)
        entry["sha256"] = hashlib.sha256(js.read_bytes()).hexdigest()
        manifest.write_text(json.dumps(original, separators=(",", ":")) + "\n")
        run(refusal=b"Web rebuild mismatch")

    def test_valid_generated_files_cannot_substitute_for_unique_result(self):
        run, *_ = self.prepare(
            SOURCE.replace(
                "result == (enabled && value > 0)", "enabled || result == false"
            )
        )
        run(refusal=b"require a proved module and unique export")

    @unittest.skipUnless(
        os.getenv("SEMAPRAX_INLINE") and os.getenv("SEMAPRAX_INLINE_BUILDER"),
        "SEMAPRAX_INLINE and SEMAPRAX_INLINE_BUILDER required",
    )
    def test_rust_export(self):
        inline = os.environ["SEMAPRAX_INLINE"]
        builder = os.environ["SEMAPRAX_INLINE_BUILDER"]
        source = SOURCE.replace(
            '@id("demo.main")',
            '@id("demo.other") fn other() -> i64 ensures result == 1 { 1 }\n\n@id("demo.main")',
        )
        run, d, _, _, _ = self.prepare(source)
        host, receipt = d / "host.rs", d / "receipt.json"
        host_text = 'semaprax! { mod demo; exports ["demo.permit"]; imports []; capabilities []; source file; }\n'
        host.write_text(host_text)
        rust = ["--rust-source", host, "--inline", inline, "--builder", builder]

        raw = run(*rust)
        report = json.loads(raw)
        self.assertEqual(report["schema"], "semaprax.checked-exports.v2")
        self.assertEqual(report["proof"]["input"]["selected_export"], "demo.permit")
        self.assertEqual(
            report["scope"], "source_proof_and_generated_files_and_rust_selection"
        )
        self.assertEqual(
            report["proof"]["input"]["rust_source"],
            "sha256:" + hashlib.sha256(host_text.encode()).hexdigest(),
        )
        for name, tool in (("inline", inline), ("builder", builder)):
            self.assertEqual(report["tools"][name], "sha256:" + self.tool_hash(tool))
        receipt.write_bytes(raw)
        verdict = json.loads(run(*rust, "--verify", receipt, "--verdict"))
        self.assertEqual(verdict["schema"], "semaprax.checked-exports-verdict.v2")
        self.assertEqual(verdict["full"], "sha256:" + hashlib.sha256(raw).hexdigest())
        for selected in ('"demo.other"', '"demo.permit", "demo.other"'):
            host.write_text(host_text.replace('"demo.permit"', selected))
            run(*rust, refusal=b"inline preview refused")
        host.write_text(host_text + "// changed\n")
        run(*rust, "--verify", receipt, refusal=b"stale receipt")
        host.write_text(host_text)
        for partial in (
            ["--rust-source", host],
            ["--inline", inline],
            ["--builder", builder],
        ):
            run(*partial, refusal=b"Rust options")
            run(*rust, *partial, refusal=b"Rust options")
        if os.name == "posix":
            # Same preview bytes through a different executable invalidate replay.
            other = d / "alternate"
            other.write_text("#!/bin/sh\nexec " + shlex.quote(inline) + ' "$@"\n')
            other.chmod(0o700)
            args = [other if arg == inline else arg for arg in rust]
            run(*args, "--verify", receipt, refusal=b"stale receipt")
        self.assertEqual(receipt.read_bytes(), raw)

    @staticmethod
    def tool_hash(tool):
        with Path(tool).open("rb") as stream:
            return hashlib.file_digest(stream, "sha256").hexdigest()
