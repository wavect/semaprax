"""Opt-in list-law proof and concrete contract-trace regression."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

SPX = os.environ.get("SPX", "")
PY = sys.executable
TMPDIR = os.environ.get("TMPDIR", "")
ROOT = Path(__file__).resolve().parents[2]
LIBRARY = (ROOT / "std/list/src/list.spx").read_text()
CALLBACKS = """
@id("app.inc") fn increment(x: i64) -> i64 { x + 1 }
@id("app.even") fn even(x: i64) -> bool { x % 2 == 0 }
@id("app.empty") fn empty() -> i64 {
    let output = filter(map(range(0, 0), increment), even);
    i64_from_usize(vec_len<i64>(output))
}
@id("app.duplicates") fn duplicates() -> i64 {
    let output = filter(map(vec_of<i64>(1, 1, 2, 1), increment), even);
    i64_from_usize(vec_len<i64>(output))
}
@id("app.large") fn large() -> i64 {
    let output = filter(map(range(0, 1000), increment), even);
    i64_from_usize(vec_len<i64>(output))
}
@id("app.overflow") fn overflow() -> i64 {
    let output = map(vec_of<i64>(0, 1, 9223372036854775807), increment);
    i64_from_usize(vec_len<i64>(output))
}
@id("app.main") fn main() -> i64 {
    let output = filter(map(range(0, 7), increment), even);
    i64_from_usize(vec_len<i64>(output))
}
"""


@unittest.skipUnless(
    all(p and Path(p).is_absolute() for p in (SPX, PY, TMPDIR)),
    "absolute SPX, PY with z3, and TMPDIR required",
)
class ListLaws(unittest.TestCase):
    def test_map_filter_laws_replay_and_concrete_traces(self):
        with tempfile.TemporaryDirectory(prefix="list-laws-", dir=TMPDIR) as work:
            root = Path(work).resolve()
            source, receipt = root / "laws.spx", root / "receipt.json"
            original = LIBRARY + CALLBACKS

            def verify(text, code, *extra):
                source.write_text(text)
                out = subprocess.run(
                    [
                        SPX,
                        "verify",
                        "--contracts",
                        str(source),
                        "--list-laws",
                        "--solver",
                        PY,
                        "--scratch",
                        str(root),
                        *map(str, extra),
                    ],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(out.returncode, code, (out.stdout[-980:], out.stderr))
                if code == 2:
                    self.assertEqual(out.stdout, b"")
                    return None, None
                return out.stdout, json.loads(out.stdout)

            raw, good = verify(original, 0, "--full")
            self.assertEqual(good["status"], "proved")
            self.assertEqual(good["engine"], "list_laws")
            rows = good["analysis"]["functions"]
            self.assertTrue(
                any(
                    r["operation"] == "map"
                    and r["callback"] == "app.inc"
                    and r["status"] == "proved"
                    for r in rows
                )
            )
            self.assertTrue(
                any(
                    r["operation"] == "filter"
                    and r["callback"] == "app.even"
                    and r["status"] == "proved"
                    for r in rows
                )
            )
            self.assertEqual(good["schema"], "semaprax.list-law-verification.v1")
            self.assertEqual(good["analysis"]["scope"]["max_length"], 16777216)
            self.assertEqual(
                good["analysis"]["scope"]["callbacks_with_faults"], ["app.inc"]
            )
            for row in rows:
                self.assertEqual(
                    {o["name"] for o in row["obligations"] if o["status"] == "proved"},
                    {"init", "get", "capacity", "step", "exit", "decrease", "usize"},
                )
                if row["operation"] == "map":
                    self.assertEqual(row["callback_fault"]["args"], [[2**63 - 1]])
                    self.assertEqual(
                        row["callback_fault"]["status"]["domain_id"],
                        "semaprax.arithmetic.v1",
                    )
                else:
                    self.assertEqual(row["callback_safety"], "total")
            receipt.write_bytes(raw)
            _, replay = verify(original, 0, "--replay", receipt)
            self.assertEqual(replay["status"], "proved")

            verify(original.replace("x + 1", "x + 2"), 2, "--replay", receipt)
            verify(original, 2, "--list-laws")
            verify(original, 2, "--record-rank", "app.inc", "x")

            map_line = (
                "output = vec_push<T>(output, callback(vec_get<T>(values, index)));"
            )
            filter_line = "output = vec_push<T>(output, item);"
            for broken in [
                original.replace(
                    map_line, "let discarded = callback(vec_get<T>(values, index));"
                ),
                original.replace(filter_line, filter_line + " " + filter_line),
            ]:
                self.assertNotEqual(broken, original)
                verify(broken, 2, "--replay", receipt)
                _, failure = verify(broken, 3, "--full")
                self.assertEqual(failure["status"], "refuted")
                (row,) = [
                    r
                    for r in failure["analysis"]["functions"]
                    if r["status"] == "refuted"
                ]
                self.assertEqual(row["replay"]["mode"], "interpreter_trace")
                if row["operation"] == "map":
                    self.assertEqual(
                        row["replay"]["outcome"], dict(kind="returned", value=0)
                    )
                else:
                    self.assertEqual(
                        row["replay"]["status"]["domain_id"], "semaprax.vec.v1"
                    )
                    self.assertEqual(row["replay"]["status"]["code"], 1)

            computed = original.replace(
                "map(range(0, 7), increment)",
                "map(range(0, 7), if true { increment } else { increment })",
            )
            self.assertNotEqual(computed, original)
            _, incomplete = verify(computed, 4, "--full")
            self.assertEqual(incomplete["status"], "incomplete")

            source.write_text(original)
            for target, expected in [
                ("app.empty", 0),
                ("app.duplicates", 3),
                ("app.large", 500),
            ]:
                trace = subprocess.run(
                    [
                        SPX,
                        "interpret",
                        str(source),
                        "--function",
                        target,
                        "--contract-trace",
                    ],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(trace.returncode, 0, trace.stderr)
                report = json.loads(trace.stdout)
                self.assertEqual(report["schema"], "semaprax.contract-trace.v1")
                self.assertEqual(
                    report["outcome"], {"kind": "returned", "value": expected}
                )
            trace = subprocess.run(
                [
                    SPX,
                    "interpret",
                    str(source),
                    "--function",
                    "app.overflow",
                    "--contract-trace",
                ],
                cwd=root,
                capture_output=True,
                timeout=120,
            )
            self.assertEqual(trace.returncode, 1, trace.stderr)
            failure = json.loads(trace.stdout)["outcome"]
            self.assertEqual(failure["kind"], "failed")
            self.assertEqual(failure["status"]["domain_id"], "semaprax.arithmetic.v1")

    def test_joined_program_replay(self):
        fixture = ROOT / "benchmarks/cross-language-v1/ailang/pipeline/bundled"
        with tempfile.TemporaryDirectory(
            prefix="joined-list-laws-", dir=TMPDIR
        ) as work:
            root = Path(work).resolve()
            project = Path(shutil.copytree(fixture, root / "consumer"))
            manifest = project / "semaprax.toml"
            tests = project / "src/tests.spx"
            tests.write_text("""module consumer.tests;
use function @id("std.list.map") from std.list as map;

@id("consumer.tests.decrement")
fn decrement(value: i64) -> i64
{
    value - 1
}

@id("consumer.tests.main")
fn main() -> i64
{
    let output = map<i64>(vec_with_capacity<i64>(0usize), decrement);
    i64_from_usize(vec_len<i64>(output))
}
""")

            def run(code, *args):
                proc = subprocess.run(
                    [SPX, *args], cwd=project, capture_output=True, timeout=120
                )
                self.assertEqual(
                    proc.returncode, code, (proc.stdout[-700:], proc.stderr)
                )
                if code == 2:
                    self.assertFalse(proc.stdout)
                return proc.stdout

            run(0, "lock", ".", "--write")
            cmd = [
                "verify",
                "--contracts",
                str(manifest),
                "--list-laws",
                "--solver",
                PY,
                "--scratch",
                str(root),
            ]
            raw = run(0, *cmd, "--full")
            full = json.loads(raw)
            self.assertEqual(full["project"]["scope"], "list_law_calls")
            self.assertEqual(
                {row["callback"] for row in full["analysis"]["functions"]},
                {"consumer.increment", "consumer.even"},
            )
            self.assertNotIn(b"consumer.tests.decrement", raw)
            lock = project / "semaprax.lock"
            self.assertEqual(
                full["project"]["lock"], json.loads(lock.read_bytes())["digest"]
            )
            receipt = root / "receipt.json"
            receipt.write_bytes(raw)
            self.assertEqual(
                json.loads(run(0, *cmd, "--replay", str(receipt)))["status"], "proved"
            )
            receipt.write_bytes(raw + b" ")
            run(2, *cmd, "--replay", str(receipt))
            receipt.write_bytes(raw)
            for path, old, new in [
                (project / "src/app.spx", "value + 1", "value + 2"),
                (manifest, "^0.1.0", "0.1.0"),
                (lock, "sha256:", "sha256:0"),
            ]:
                original = path.read_text()
                self.assertIn(old, original)
                path.write_text(original.replace(old, new, 1))
                run(2, *cmd, "--replay", str(receipt))
                path.write_text(original)

    def test_incomplete_solver_and_altered_iteration(self):
        sys.path.insert(0, str(Path(__file__).resolve().parent))
        self.addCleanup(sys.path.pop, 0)
        import list_laws
        import review

        data = (LIBRARY + CALLBACKS).encode()
        compiler = Path(SPX)
        raw, binary = review.compile_snapshot(compiler, data)
        with patch.object(
            list_laws.z3.Solver, "check", return_value=list_laws.z3.unknown
        ):
            result = list_laws.analyze(compiler, data, raw, binary)
        self.assertEqual(result["status"], "incomplete")
        self.assertEqual({r["reason"] for r in result["functions"]}, {"solver_unknown"})
        graph = review.decode(raw)
        node = next(n for n in graph["nodes"] if n.get("template") == "std.list.map")
        node["body"]["statements"][3]["condition"]["op"] = "<="
        result = list_laws.analyze(compiler, data, review.encode(graph), binary)
        self.assertEqual(result["status"], "incomplete")


if __name__ == "__main__":
    unittest.main()
