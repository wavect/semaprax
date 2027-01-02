"""Opt-in CLI batch verification and receipt custody regressions."""

import hashlib
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

HERE = Path(__file__).resolve().parent
SPX = os.environ.get("SPX")
SOLVER = Path(sys.executable).absolute()
SOURCE = '''module batch;

@id("batch.identity")
fn identity(x: i64) -> i64
    ensures result == x
{
    x
}

@id("app.main")
fn main() -> i64
    ensures result == 1
{
    identity(1)
}
'''
BAD = SOURCE.replace("    x\n}", "    0\n}")
PARTIAL = SOURCE.replace("    ensures result == x\n", "")


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


@unittest.skipUnless(SPX and Path(SPX).is_absolute() and importlib.util.find_spec("z3"),
                     "absolute SPX and local z3-solver required")
class CompilerBatch(unittest.TestCase):
    def test_calendar_receipt_is_independent_of_neighbor_order(self):
        # The two calendar cases are the exact inputs used in the 34-file run.
        root = HERE.parents[1] / "benchmarks/cross-language-v1/ailang"
        sys.path.insert(0, str(root / "proof-obligations-v1"))
        try:
            from matrix_cases import calendar
        finally:
            sys.path.pop(0)
        good, bad, _ = calendar(root)
        with tempfile.TemporaryDirectory() as name:
            folder = Path(name).resolve()
            scratch = folder / "scratch"
            scratch.mkdir()
            a, b, c = (folder / f"{i}.spx" for i in range(3))
            a.write_bytes(good.spx)
            b.write_bytes(bad.spx)
            c.write_text(SOURCE)

            def verify(paths):
                args = [SPX, "verify", "--contracts"]
                if len(paths) > 1:
                    args.append("--batch")
                result = subprocess.run(
                    [*args, *paths, "--full", "--solver", SOLVER, "--scratch", scratch],
                    capture_output=True, timeout=60,
                )
                self.assertEqual(result.returncode, 3, result.stderr)
                return json.loads(result.stdout)

            expected = verify([b])
            self.assertEqual(expected["status"], "refuted")
            for paths in ([a, c, b], [c, b, a], [b, a, c]):
                rows = verify(paths)["modules"]
                self.assertEqual(rows[paths.index(b)]["receipt"], expected)
            self.assertEqual(list(scratch.iterdir()), [])

    def test_batch_parity_replay_precedence_and_refusals(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name).resolve()
            scratch = root / "scratch"
            scratch.mkdir()
            first, second, third = (root / f"{item}.spx" for item in ("a", "b", "c"))
            first.write_text(SOURCE)
            second.write_text(SOURCE)  # Identical stable IDs are legal in distinct modules.
            third.write_text(PARTIAL)
            receipt = root / "batch.json"

            def run(paths, *extra, code=0, batch=True, solver=SOLVER, deadline="30000"):
                args = [SPX, "verify", "--contracts"]
                if batch:
                    args.append("--batch")
                args += [str(p) for p in paths]
                args += ["--full", "--solver", str(solver), "--scratch", str(scratch), "--timeout-ms", deadline]
                result = subprocess.run(args + list(map(str, extra)), capture_output=True, timeout=120)
                self.assertEqual(result.returncode, code, (result.stderr, result.stdout[-800:]))
                self.assertEqual(list(scratch.iterdir()), [])
                if code == 2:
                    self.assertEqual(result.stdout, b"")
                    return result.stdout, None
                return result.stdout, json.loads(result.stdout)

            raw, report = run([first, second])
            self.assertEqual((report["schema"], report["authority"], report["runtime_limits_proved"], report["status"]),
                             ("semaprax.contract-batch.v1", "none", False, "proved"))
            self.assertEqual([row["path_digest"] for row in report["modules"]],
                             [digest(str(path).encode("utf-8")) for path in (first, second)])
            for path, row in zip((first, second), report["modules"], strict=True):
                _, single = run([path], batch=False)
                self.assertEqual(row["receipt"], single)
            receipt.write_bytes(raw)
            replay, _ = run([first, second], "--replay", receipt)
            self.assertEqual(replay, raw)
            run([second, first], "--replay", receipt, code=2)
            second.write_text(SOURCE + "\n")
            run([first, second], "--replay", receipt, code=2)
            second.write_text(SOURCE)
            changed = json.loads(raw)
            changed["modules"][0]["receipt"]["compiler"] = "sha256:" + "0" * 64
            receipt.write_text(json.dumps(changed, sort_keys=True, separators=(",", ":")) + "\n")
            run([first, second], "--replay", receipt, code=2)

            second.write_text(BAD)
            _, mixed = run([first, second, third], code=3)
            self.assertEqual(mixed["status"], "refuted")
            self.assertEqual([item["receipt"]["status"] for item in mixed["modules"]],
                             ["proved", "refuted", "incomplete"])
            second.write_text(SOURCE)
            _, partial = run([first, third], code=4)
            self.assertEqual(partial["status"], "incomplete")

            invalid = root / "invalid.spx"
            invalid.write_text("module invalid; fn main() -> i64 { true }\n")
            for paths, extra in [([first], []), ([first, first], []), ([first, root], []),
                                 ([first, invalid], []), ([first, second], ["--session"]),
                                 ([first] * 65, [])]:
                run(paths, *extra, code=2)
            run([first, second], deadline="0", code=2)
            if os.name == "posix" and Path("/bin/sh").exists():
                stall = root / "solver"
                stall.write_text("#!/bin/sh\nexec /bin/sleep 5\n")
                stall.chmod(0o700)
                run([first, second], solver=stall, deadline="300", code=2)
                stall.write_text("#!/bin/sh\necho '{\"modules\":[]}'\n")
                run([first, second], solver=stall, code=2)


class BatchDrift(unittest.TestCase):
    def test_solver_library_changed_between_modules(self):
        sys.path.insert(0, str(HERE))
        try:
            import compiler_batch
        finally:
            sys.path.pop(0)
        with tempfile.TemporaryDirectory() as name:
            root = Path(name).resolve()
            compiler, library = root / "compiler", root / "library"
            compiler.write_bytes(b"compiler")
            library.write_bytes(b"solver")
            first, second = root / "first.spx", root / "second.spx"
            first.write_text(SOURCE)
            second.write_text(SOURCE)

            def verify(exe, source, *args, **kwargs):
                scope = compiler_batch.review._tool_reads.get()
                scope.select_library(library)
                identity = compiler_batch.review._file_digest(library)
                report = dict(schema="semaprax.contract-verification.v1", authority="none",
                              status="proved", runtime_limits_proved=False,
                              source=digest(source.read_bytes()), compiler=digest(exe.read_bytes()),
                              tools={"library": identity})
                library.write_bytes(b"solvEr")
                return 0, compiler_batch.review.encode(report)

            with mock.patch.object(compiler_batch.compiler_verify, "_verify", side_effect=verify):
                with self.assertRaisesRegex(ValueError, "solver library byte drift"):
                    compiler_batch.verify_batch(compiler, [first, second], None)

    def test_source_and_tool_drift_refused_before_publication(self):
        sys.path.insert(0, str(HERE))
        try:
            import compiler_batch
        finally:
            sys.path.pop(0)
        with tempfile.TemporaryDirectory() as name:
            root = Path(name).resolve()
            first, second = root / "a.spx", root / "b.spx"
            first.write_text(SOURCE)
            second.write_text(SOURCE)
            compiler = root / "compiler"
            compiler.write_bytes(b"compiler")
            tools, binary = {"review": {}}, digest(b"compiler")

            def fake_verify(compiler, source, *args, **kwargs):
                report = {"schema": "semaprax.contract-verification.v1", "authority": "none",
                          "status": "proved", "runtime_limits_proved": False, "source": digest(source.read_bytes()),
                          "compiler": binary, "tools": tools}
                return 0, (json.dumps(report, sort_keys=True, separators=(",", ":")) + "\n").encode()

            for drift in ("source", "tools"):
                first.write_text(SOURCE)
                with self.subTest(drift=drift):
                    def run(*args, **kwargs):
                        result = fake_verify(*args, **kwargs)
                        if drift == "source" and args[1] == second:
                            first.write_text(SOURCE + "\n")
                        return result
                    final = ({"review": {"changed": digest(b"changed")}}, binary) if drift == "tools" else (tools, binary)
                    with mock.patch.object(compiler_batch.compiler_verify, "_verify", side_effect=run), \
                         mock.patch.object(compiler_batch.compiler_verify, "checked_identities", return_value=final):
                        with self.assertRaisesRegex(ValueError, "batch source or tool drift"):
                            compiler_batch.verify_batch(compiler, [first, second], None)


if __name__ == "__main__":
    unittest.main()
