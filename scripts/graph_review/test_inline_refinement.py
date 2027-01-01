"""Opt-in paired inline refinement without executing Rust host code."""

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
class LiveInlineRefinement(unittest.TestCase):
    def paired_runner(self, root, *options):
        compiler, inline, builder = TOOLS
        before, after = root / "before.rs", root / "after.rs"
        marker = root / "executed"

        def run(left, right, code, *extra):
            before.write_text(left)
            after.write_text(right)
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
                    "--rust-before",
                    before,
                    "--rust-after",
                    after,
                    "--inline",
                    inline,
                    "--builder",
                    builder,
                    "--root",
                    "math.apply",
                    "--same-return",
                    *options,
                    *extra,
                ],
                cwd=root,
                capture_output=True,
                timeout=120,
            )
            self.assertEqual(proc.returncode, code, (proc.stderr, proc.stdout[-900:]))
            self.assertFalse(marker.exists(), "Rust caller or build script executed")
            self.assertEqual(before.read_text(), left)
            self.assertEqual(after.read_text(), right)
            if code == 2:
                self.assertEqual(proc.stdout, b"")
                self.assertTrue(proc.stderr)
                return None
            self.assertEqual(proc.stderr, b"")
            return proc.stdout

        return run

    def test_inline_computed_match_selector_refinement_and_receipt(self):
        example = (
            HERE.parents[1] / "examples/calculator-rust/inline-functions/lowbits.rs"
        )
        source = example.read_text()
        exact = "result == if (value & 3) == 0 { 10 } else if (value & 3) == 1 { 20 } else if (value & 3) == 2 { 30 } else { 42 }"
        self.assertIn(exact, source)
        old = source.replace(exact, "result >= 0 && result <= 42")
        self.assertIn("match value & 3", old)
        new = old.replace("match value & 3", "match (value ^ 1) & 3")
        self.assertNotEqual(old, new)
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            run = self.paired_runner(root, "--equivalent")
            raw = run(old, new, 3)
            report = json.loads(raw)
            self.assertEqual(report["violations"], ["changed_return"])
            self.assertEqual(report["scope"], "inline_semaprax_only")
            queries = {row["name"]: row for row in report["queries"]}
            for name in (
                "lost_input",
                "gained_input",
                "added_result",
                "removed_result",
            ):
                self.assertEqual(queries[name]["status"], "unsat")
            self.assertEqual(queries["changed_return"]["status"], "sat")
            witness = report["observations"][queries["changed_return"]["observation"]]
            self.assertNotEqual(
                witness["before"]["evidence"]["outcome"]["value"],
                witness["after"]["evidence"]["outcome"]["value"],
            )
            receipt = root / "receipt.json"
            receipt.write_bytes(raw)
            self.assertEqual(run(old, new, 3, "--verify", receipt), raw)
            run(
                old,
                new.replace("match (value ^ 1) & 3", "match (value ^ 2) & 3"),
                2,
                "--verify",
                receipt,
            )

    def test_inline_word_helper_refinement_and_receipt(self):
        _, inline, builder = TOOLS
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            before = root / "before.rs"
            marker = root / "executed"
            old = f"""semaprax! {{
    mod math;
    private fn word(x: i64) -> i64 ensures (result >= 0 && result <= 255) {{ x & 255 }}
    fn apply(x: i64) -> i64 ensures (result >= 0 && result <= 255) {{ word(x) }}
}}
fn main() {{ std::fs::write({json.dumps(str(marker))}, "executed").unwrap(); }}
"""
            new = old.replace("x & 255", "(x ^ 1) & 255")
            (root / "build.rs").write_text(
                f'fn main() {{ std::fs::write({json.dumps(str(marker))}, "built").unwrap(); }}\n'
            )

            run = self.paired_runner(root)
            raw = run(old, new, 3)
            report = json.loads(raw)
            self.assertEqual(report["scope"], "inline_semaprax_only")
            self.assertEqual(report["profile"], "pure-bool-i64-calls-bitwise.v1")
            self.assertEqual(report["violations"], ["changed_return"])
            self.assertEqual(
                report["tools"]["inline"], digest(Path(inline).read_bytes())
            )
            self.assertEqual(
                report["tools"]["builder"], digest(Path(builder).read_bytes())
            )
            for side, text in (("before", old), ("after", new)):
                snapshot = report["snapshots"][side]
                self.assertEqual(snapshot["rust_source"], digest(text.encode()))
                self.assertRegex(snapshot["source"], r"^sha256:[0-9a-f]{64}$")
                self.assertNotEqual(snapshot["source"], snapshot["rust_source"])
                self.assertEqual(
                    snapshot["dependencies"]["paths"]["math.word"],
                    ["math.apply", "math.word"],
                )
            self.assertNotEqual(
                report["snapshots"]["before"]["source"],
                report["snapshots"]["after"]["source"],
            )
            receipt = root / "receipt.json"
            receipt.write_bytes(raw)
            brief = json.loads(
                run(old, new, 3, "--verify", receipt, "--max-bytes", "2048")
            )
            self.assertEqual(brief["scope"], "inline_semaprax_only")
            self.assertEqual(brief["profile"], report["profile"])
            self.assertEqual(brief["evidence"], digest(raw))
            verdict_raw = run(
                old, new, 3, "--verify", receipt, "--verdict", "--max-bytes", "512"
            )
            verdict = json.loads(verdict_raw)
            self.assertEqual(
                verdict,
                {
                    "schema": "semaprax.contract-refinement-verdict.v1",
                    "full": digest(raw),
                    "authority": "none",
                    "scope": "inline_semaprax_only",
                    "profile": report["profile"],
                    "root": "math.apply",
                    "status": report["status"],
                    "policy": report["policy"],
                    "violations": report["violations"],
                    "proofs": {
                        side: proof["status"]
                        for side, proof in report["proofs"].items()
                    },
                    "unknown": [
                        q["name"] for q in report["queries"] if q["status"] == "unknown"
                    ],
                },
            )
            projected = root / "verdict.json"
            projected.write_bytes(verdict_raw)
            run(old, new, 2, "--verify", projected)
            run(old + "// host-only change\n", new, 2, "--verify", receipt)
            run(old, new, 2, "--before", before)


if __name__ == "__main__":
    unittest.main()
