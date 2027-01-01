"""Opt-in inline Rust shorthand contract verification, without Rust execution."""

import hashlib
import importlib.util
import json
import os
from pathlib import Path
from unittest.mock import patch
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
TOOLS = [
    os.environ.get(name)
    for name in ("SPX", "SEMAPRAX_INLINE", "SEMAPRAX_INLINE_BUILDER")
]


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


@unittest.skipUnless(
    all(value and Path(value).is_absolute() for value in TOOLS)
    and importlib.util.find_spec("z3"),
    "set absolute SPX, SEMAPRAX_INLINE and SEMAPRAX_INLINE_BUILDER and install Z3",
)
class LiveInlineContracts(unittest.TestCase):
    def test_inline_tails_proof_and_edited_arm(self):
        failed = self.check_edit(
            "tails.rs", "math.classify", "..=0 if enabled", "..0 if enabled"
        )
        self.assertEqual(failed["args"], ["0", "true"])

    def test_inline_extrema_proof_and_wrong_limit(self):
        failed = self.check_edit(
            "extrema.rs", "math.level", "sample.min(42)", "sample.min(41)"
        )
        self.assertGreaterEqual(int(failed["args"][0]), 42)

    def test_inline_match_predicates(self):
        failed = self.check_edit("predicates.rs", "math.category", "x < 10", "x < 9")
        self.assertEqual(failed["args"], ["9", "true"])
        self.assertEqual(failed["replay"]["mode"], "interpreter_trace")

    def test_inline_operand_match(self):
        failed = self.check_edit("operand.rs", "math.score", "200..=299", "200..=298")
        self.assertEqual(failed["args"], ["299", "true"])
        self.assertEqual(failed["replay"]["mode"], "interpreter_trace")

    def test_inline_membership(self):
        failed = self.check_edit(
            "membership.rs", "math.accepted", "200..=299", "200..=298"
        )
        self.assertEqual(failed["args"], ["299", "true"])
        self.assertEqual(failed["replay"]["mode"], "interpreter_trace")

    def test_inline_retry(self):
        failed = self.check_edit("retry.rs", "math.retry", "500..=599", "500..=598")
        self.assertEqual(failed["args"][0], "599")
        self.assertIn(int(failed["args"][1]), range(3))
        self.assertEqual(failed["args"][2], "true")
        self.assertEqual(failed["replay"]["mode"], "interpreter_trace")

    def test_inline_external_module_receipt_and_refusals(self):
        compiler, inline, builder = TOOLS
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            host, module, receipt = (
                root / "host.rs",
                root / "shared.spx",
                root / "receipt.json",
            )
            host.write_text(
                'semaprax! { mod math; exports ["math.identity"]; imports []; capabilities []; source file; }\n'
            )
            source = (
                "module inline.math;\n"
                '@id("math.identity") fn identity(x: i64) -> i64 ensures result == x { x }\n'
                '@id("math.main") fn main() -> i64 { 0 }\n'
            )
            module.write_text(source)
            base = [
                sys.executable,
                "-I",
                "-B",
                str(HERE / "verify_contracts.py"),
                "--compiler",
                compiler,
                "--scratch",
                str(root),
                "--rust-source",
                str(host),
                "--inline",
                inline,
                "--builder",
                builder,
            ]

            def run(expected, *extra):
                proc = subprocess.run(
                    base + list(map(str, extra)),
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(
                    proc.returncode, expected, (proc.stderr, proc.stdout[-900:])
                )
                if expected == 2:
                    self.assertEqual(proc.stdout, b"")
                    self.assertTrue(proc.stderr)
                else:
                    self.assertEqual(proc.stderr, b"")
                return proc.stdout

            self.assertEqual(
                json.loads(run(4, "--module", module))["status"], "incomplete"
            )
            source = source.replace("i64 { 0 }", "i64 ensures result == 0 { 0 }")
            module.write_text(source)
            raw = run(0, "--module", module)
            report = json.loads(raw)
            self.assertEqual(report["status"], "proved")
            self.assertEqual(report["input"]["source"], digest(source.encode()))
            self.assertEqual(report["input"]["source_kind"], "file")
            self.assertEqual(report["input"]["rust_source"], digest(host.read_bytes()))
            receipt.write_bytes(raw)
            verdict = json.loads(
                run(0, "--module", module, "--verify", receipt, "--verdict")
            )
            self.assertEqual(verdict["full"], digest(raw))
            original = host.read_bytes()
            host.write_bytes(original + b"// changed host\n")
            run(2, "--module", module, "--verify", receipt)
            host.write_bytes(original)
            module.write_text(source + "\n// changed\n")
            run(2, "--module", module, "--verify", receipt)
            module.write_text(source)
            link = root / "link.spx"
            link.symlink_to(module)
            run(2, "--module", link)
            run(2, "--module", module, "--module", module)
            # A different valid inline lowering cannot substitute for the file.
            host.write_text(
                "semaprax! { mod math; fn identity(x: i64) -> i64 { x } }\n"
            )
            run(2, "--module", module)

    def test_external_module_projection_and_replacement(self):
        import verify_contracts

        compiler, inline, builder = map(Path, TOOLS)
        with tempfile.TemporaryDirectory() as work:
            host, module = Path(work) / "host.rs", Path(work) / "shared.spx"
            host.write_text("semaprax! { mod math; }")
            module.write_bytes(b"module math;")

            def inputs():
                return verify_contracts.inline_inputs(
                    compiler, [host], inline, builder, module=module
                )

            with patch.object(
                verify_contracts, "_inline_preview", return_value=b"other"
            ):
                with (
                    self.assertRaisesRegex(ValueError, "projection mismatch"),
                    inputs(),
                ):
                    self.fail("mismatched preview reached the proof")
            with patch.object(
                verify_contracts, "_inline_preview", return_value=module.read_bytes()
            ):
                with (
                    self.assertRaisesRegex(ValueError, "changed during verification"),
                    inputs(),
                ):
                    replacement = module.with_name("replacement.spx")
                    replacement.write_bytes(module.read_bytes())
                    replacement.replace(module)

    def check_edit(self, name, target, original, replacement):
        compiler, inline, builder = TOOLS
        example = HERE.parents[1] / "examples/calculator-rust/inline-functions" / name
        source = example.read_text()
        self.assertEqual(source.count(original), 1)
        changed = source.replace(original, replacement)
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            host, receipt = root / "host.rs", root / "receipt.json"

            def run(text, code, *extra):
                host.write_text(text)
                proc = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        HERE / "verify_contracts.py",
                        "--compiler",
                        compiler,
                        "--scratch",
                        root,
                        "--rust-source",
                        host,
                        "--inline",
                        inline,
                        "--builder",
                        builder,
                        *extra,
                    ],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(
                    proc.returncode, code, (proc.stderr, proc.stdout[-900:])
                )
                self.assertEqual(host.read_text(), text)
                if code == 2:
                    self.assertEqual(proc.stdout, b"")
                    self.assertTrue(proc.stderr)
                else:
                    self.assertEqual(proc.stderr, b"")
                return proc.stdout

            raw = run(source, 0)
            report = json.loads(raw)
            self.assertEqual(report["status"], "proved")
            self.assertEqual(report["scope"], "inline_semaprax_only")
            receipt.write_bytes(raw)
            verdict = json.loads(
                run(source, 0, "--verify", receipt, "--verdict", "--max-bytes", "512")
            )
            self.assertEqual(verdict["full"], digest(raw))
            self.assertEqual(verdict["scope"], "inline_semaprax_only")
            run(changed, 2, "--verify", receipt)
            broken = json.loads(run(changed, 3))
            row = next(item for item in broken["functions"] if item["id"] == target)
            failed = next(
                item for item in row["obligations"] if item["status"] == "refuted"
            )
            self.assertEqual(failed["phase"], "ensures")
            self.assertEqual(failed["replay"]["failure"]["phase"], "ensures")
            return failed

    def test_inline_proof_replay_receipt_and_refusals(self):
        compiler, inline, builder = TOOLS
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            host = root / "host.rs"
            marker = root / "executed"
            source = f"""semaprax! {{
    mod math;
    fn identity(x: i64) -> i64 ensures (result == x) {{ x }}
}}
fn main() {{ std::fs::write({json.dumps(str(marker))}, "executed").unwrap(); }}
"""
            (root / "build.rs").write_text(
                f'fn main() {{ std::fs::write({json.dumps(str(marker))}, "built").unwrap(); }}\n'
            )

            def run(text, code, *extra, selected_builder=builder):
                host.write_text(text)
                cmd = [
                    sys.executable,
                    "-I",
                    "-B",
                    HERE / "verify_contracts.py",
                    "--compiler",
                    compiler,
                    "--scratch",
                    root,
                    "--rust-source",
                    host,
                    "--inline",
                    inline,
                    "--builder",
                    selected_builder,
                    *extra,
                ]
                proc = subprocess.run(cmd, cwd=root, capture_output=True, timeout=120)
                self.assertEqual(
                    proc.returncode, code, (proc.stderr, proc.stdout[-900:])
                )
                self.assertFalse(
                    marker.exists(), "Rust caller or build script executed"
                )
                if code == 2:
                    self.assertEqual(proc.stdout, b"")
                    self.assertTrue(proc.stderr)
                    return None
                self.assertEqual(proc.stderr, b"")
                return proc.stdout

            raw = run(source, 0)
            report = json.loads(raw)
            self.assertEqual(report["status"], "proved")
            self.assertEqual(report["scope"], "inline_semaprax_only")
            self.assertNotIn(str(marker).encode(), raw)
            self.assertEqual(report["input"]["rust_source"], digest(source.encode()))
            self.assertEqual(
                report["tools"]["inline"], digest(Path(inline).read_bytes())
            )
            self.assertEqual(
                report["tools"]["builder"], digest(Path(builder).read_bytes())
            )
            self.assertEqual(
                {row["id"] for row in report["functions"]},
                {"math.identity", "math.main"},
            )
            self.assertTrue(
                all(row["status"] == "proved" for row in report["functions"])
            )
            receipt = root / "full.json"
            receipt.write_bytes(raw)
            verdict = json.loads(
                run(source, 0, "--verify", receipt, "--verdict", "--max-bytes", "512")
            )
            self.assertEqual(verdict["schema"], "semaprax.graph-contract-verdict.v1")
            self.assertEqual(verdict["full"], digest(raw))
            self.assertEqual(verdict["scope"], "inline_semaprax_only")
            compact = json.loads(run(source, 0, "--verify", receipt, "--compact"))
            self.assertEqual(compact["scope"], "inline_semaprax_only")
            self.assertEqual(compact["full"], digest(raw))
            run(source + "// comment only\n", 2, "--verify", receipt)

            bad = source.replace("{ x }", "{ 0 }")
            report = json.loads(run(bad, 3))
            identity = next(
                row for row in report["functions"] if row["id"] == "math.identity"
            )
            failed = next(
                o for o in identity["obligations"] if o["status"] == "refuted"
            )
            self.assertEqual(failed["replay"]["mode"], "interpreter_trace")
            self.assertEqual(failed["replay"]["failure"]["phase"], "ensures")
            missing = source.replace(" ensures (result == x)", "")
            report = json.loads(run(missing, 4))
            self.assertEqual(report["status"], "incomplete")
            self.assertIn(
                "math.identity",
                {r["id"] for r in report["functions"] if r["status"] == "incomplete"},
            )
            run(source, 2, selected_builder=str(root / "missing-builder"))
            run(
                (
                    HERE.parents[1]
                    / "examples/calculator-rust/inline-functions/bound.rs"
                ).read_text(),
                2,
            )
            shifted = json.loads(run(source.replace("{ x }", "{ x << 1 }"), 3))
            identity = next(
                row for row in shifted["functions"] if row["id"] == "math.identity"
            )
            failure = next(
                o for o in identity["obligations"] if o["status"] == "refuted"
            )
            self.assertEqual(failure["phase"], "ensures")
            self.assertEqual(failure["replay"]["mode"], "interpreter_trace")
            self.assertEqual(failure["replay"]["failure"]["phase"], "ensures")
            run(source.replace("{ x }", "{ x <<= 1 }"), 2)

            signed = source.replace(
                "ensures (result == x) { x }",
                "ensures (result == if x < 0 { -1 } else { 0 }) { x >> 63 }",
            )
            self.assertNotEqual(signed, source)
            report = json.loads(run(signed, 0))
            self.assertEqual(report["status"], "proved")
            identity = next(
                row for row in report["functions"] if row["id"] == "math.identity"
            )
            self.assertEqual(identity["status"], "proved")

    def test_inline_match_local_proof_and_edited_arm(self):
        compiler, inline, builder = TOOLS
        example = (
            HERE.parents[1] / "examples/calculator-rust/inline-functions/match-reuse.rs"
        )
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            host, receipt = root / "host.rs", root / "full.json"

            def run(code, *extra):
                proc = subprocess.run(
                    [
                        sys.executable,
                        "-IB",
                        HERE / "verify_contracts.py",
                        "--compiler",
                        compiler,
                        "--scratch",
                        root,
                        "--rust-source",
                        host,
                        "--inline",
                        inline,
                        "--builder",
                        builder,
                        *extra,
                    ],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(
                    proc.returncode, code, (proc.stderr, proc.stdout[-900:])
                )
                if code == 2:
                    self.assertIn(b"stale receipt", proc.stderr)
                    self.assertFalse(proc.stdout)
                else:
                    self.assertFalse(proc.stderr)
                return proc.stdout

            source = example.read_bytes()
            host.write_bytes(source)
            raw = run(0)
            report = json.loads(raw)
            self.assertEqual(report["input"]["rust_source"], digest(source))
            self.assertEqual(report["scope"], "inline_semaprax_only")
            self.assertEqual(
                {r["id"]: r["status"] for r in report["functions"]},
                {"math.priority_score": "proved", "math.main": "proved"},
            )
            receipt.write_bytes(raw)
            verdict = json.loads(
                run(0, "--verify", receipt, "--verdict", "--max-bytes", "512")
            )
            self.assertEqual(verdict["full"], digest(raw))
            self.assertEqual(verdict["status"], "proved")

            self.assertEqual(source.count(b"1 => 7"), 1)
            host.write_bytes(source.replace(b"1 => 7", b"1 => 8"))
            run(2, "--verify", receipt)
            bad = json.loads(run(3))
            score = next(
                r for r in bad["functions"] if r["id"] == "math.priority_score"
            )
            failed = next(o for o in score["obligations"] if o["status"] == "refuted")
            self.assertEqual(failed["replay"]["mode"], "interpreter_trace")
            self.assertEqual(failed["replay"]["failure"]["phase"], "ensures")
            self.assertEqual(int(failed["args"][0]) & 3, 1)
            self.assertEqual(receipt.read_bytes(), raw)

    def test_change_during_preview_is_refused(self):
        import verify_contracts

        compiler, inline, builder = map(Path, TOOLS)
        with tempfile.TemporaryDirectory() as work:
            host = Path(work) / "caller.rs"
            host.write_text(
                "semaprax! { mod math; fn f() -> i64 ensures (result == 1) { 1 } }"
            )
            preview = verify_contracts._inline_preview

            def change_after_read(*args):
                out = preview(*args)
                host.write_text(host.read_text() + "// new host")
                return out

            with patch.object(
                verify_contracts, "_inline_preview", side_effect=change_after_read
            ):
                with self.assertRaisesRegex(ValueError, "changed during verification"):
                    verify_contracts.generate_inline(compiler, host, inline, builder)


if __name__ == "__main__":
    unittest.main()
