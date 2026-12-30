"""Opt-in single-source ambiguity checks for inline Rust shorthand."""

import hashlib
import importlib.util
import json
import os
from pathlib import Path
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
class LiveInlineAmbiguity(unittest.TestCase):
    def test_inline_ambiguity_proof_demonstration_and_scope(self):
        compiler, inline, builder = TOOLS
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            host = root / "host.rs"
            marker = root / "executed"
            exact = f"""semaprax! {{
    mod math;
    fn identity(x: i64) -> i64 ensures (result == x) {{ x }}
}}
fn main() {{ std::fs::write({json.dumps(str(marker))}, "executed").unwrap(); }}
"""
            weak = exact.replace("result == x", "result >= x")

            def run(text, code, *extra):
                host.write_text(text, encoding="utf-8")
                proc = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        HERE / "refinement.py",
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
                        "--root",
                        "math.identity",
                        *extra,
                    ],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(
                    proc.returncode, code, (proc.stderr, proc.stdout[-900:])
                )
                self.assertFalse(marker.exists())
                self.assertEqual(host.read_bytes(), text.encode())
                if code == 2:
                    self.assertEqual(proc.stdout, b"")
                    self.assertTrue(proc.stderr)
                    return None
                self.assertEqual(proc.stderr, b"")
                return proc.stdout

            unique = json.loads(run(exact, 0))
            self.assertEqual(unique["status"], "unique")
            self.assertEqual(unique["scope"], "inline_semaprax_only")
            self.assertEqual(unique["snapshot"]["rust_source"], digest(exact.encode()))
            self.assertRegex(unique["snapshot"]["source"], r"^sha256:[0-9a-f]{64}$")
            self.assertNotEqual(
                unique["snapshot"]["source"], unique["snapshot"]["rust_source"]
            )

            flags = ("--arg", "4", "--answer", "9", "--demonstrate")
            raw = run(weak, 3, *flags)
            report = json.loads(raw)
            self.assertEqual(report["status"], "ambiguous")
            self.assertEqual(report["scope"], "inline_semaprax_only")
            self.assertEqual(report["snapshot"]["rust_source"], digest(weak.encode()))
            self.assertRegex(report["snapshot"]["source"], r"^sha256:[0-9a-f]{64}$")
            self.assertEqual(report["second"]["proof"]["status"], "proved")
            self.assertEqual(
                report["second"]["observation"]["evidence"]["outcome"]["value"], "9"
            )
            receipt = root / "receipt.json"
            receipt.write_bytes(raw)
            brief = json.loads(
                run(weak, 3, *flags, "--verify", str(receipt), "--max-bytes", "1024")
            )
            self.assertEqual(brief["scope"], "inline_semaprax_only")
            self.assertEqual(brief["evidence"], digest(raw))
            self.assertEqual(brief["second"], report["second"]["snapshot"]["source"])
            verdict = json.loads(
                run(
                    weak,
                    3,
                    *flags,
                    "--verify",
                    str(receipt),
                    "--verdict",
                    "--max-bytes",
                    "512",
                )
            )
            self.assertEqual(
                verdict,
                {
                    "schema": "semaprax.result-ambiguity-verdict.v1",
                    "full": digest(raw),
                    "authority": "none",
                    "scope": "inline_semaprax_only",
                    "profile": report["profile"],
                    "root": "math.identity",
                    "status": "ambiguous",
                    "proposed": True,
                    "demonstrate": True,
                    "demonstrated": True,
                    "proof": "proved",
                    "query": "sat",
                },
            )
            run(
                weak + "// host-only edit\n",
                2,
                *flags,
                "--verify",
                str(receipt),
                "--verdict",
            )
            run(weak + "// host-only edit\n", 2, *flags, "--verify", str(receipt))
            run(weak, 2, "--calls")
            run(weak, 2, "--source", str(host))
            callback = """semaprax! { mod math; permit { host.math }
                import rust fn value() -> i64 effects { host.math } failure infallible;
                fn identity(x: i64) -> i64 uses { host.math } ensures (result == x) { x } }"""
            run(callback, 2)
