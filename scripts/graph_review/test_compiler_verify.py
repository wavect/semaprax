"""Opt-in end-to-end compiler contract verification and receipt replay."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
COMPILER = os.environ.get("SPX")
SOLVER = Path(sys.executable).absolute()
SOURCE = (HERE / "variant-contract.spx").read_text()


class ExplanationLimits(unittest.TestCase):
    def test_only_bounded_replayed_inputs_are_shown(self):
        sys.path.insert(0, str(HERE))
        try:
            from compiler_verify import failures
        finally:
            sys.path.pop(0)

        def item(args, mode="interpreter_wrapper"):
            return dict(
                status="refuted", replay=dict(mode=mode, args=args, phase="body")
            )

        cases = [
            item(["ignored"], "checked_graph_only"),
            item(["é" * 128]),
            item(["é" * 129]),
            item(["x" * 256] * 9),
            *[item([str(i)]) for i in range(7)],
        ]
        rows, omitted = failures(
            dict(
                functions=[
                    dict(id="f", status="incomplete", obligations=cases),
                    dict(id="g", status="refuted", obligations=cases),
                ],
                templates=[],
            )
        )
        self.assertEqual(len(rows), 8)
        self.assertEqual(omitted, 2)
        self.assertTrue(all(row["id"] == "g" for row in rows))
        self.assertEqual(rows[0]["arguments"], ["é" * 128])
        for row in rows[1:3]:
            self.assertTrue(row["arguments_omitted"])
            self.assertNotIn("arguments", row)


@unittest.skipUnless(
    COMPILER and Path(COMPILER).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and local z3-solver required",
)
class LiveCompilerVerify(unittest.TestCase):
    def test_contract_verdict_replay_and_refusals(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            source, receipt = root / "input.spx", root / "full.json"

            def run(text, code, *extra, solver=SOLVER, scratch=root):
                source.write_text(text)
                proc = subprocess.run(
                    [
                        COMPILER,
                        "verify",
                        "--contracts",
                        str(source),
                        "--solver",
                        str(solver),
                        "--scratch",
                        str(scratch),
                        *map(str, extra),
                    ],
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(
                    proc.returncode, code, (proc.stderr, proc.stdout[-900:])
                )
                if code == 2:
                    self.assertEqual(proc.stdout, b"")
                    return proc.stdout, None
                return proc.stdout, json.loads(proc.stdout)

            raw, verdict = run(SOURCE, 0)
            self.assertEqual(verdict["status"], "proved")
            self.assertEqual(verdict["authority"], "none")
            full, report = run(SOURCE, 0, "--full")
            self.assertEqual(report["status"], "proved")
            receipt.write_bytes(full)
            replay, _ = run(SOURCE, 0, "--replay", receipt)
            self.assertEqual(replay, raw)
            run(SOURCE + "\n", 2, "--replay", receipt)

            def alter_hash(value):
                if isinstance(value, dict):
                    for key, child in value.items():
                        if isinstance(child, str) and child.startswith("sha256:"):
                            value[key] = (
                                "sha256:"
                                + ("0" if child[7] != "0" else "1")
                                + child[8:]
                            )
                            return True
                        if alter_hash(child):
                            return True
                elif isinstance(value, list):
                    return any(alter_hash(item) for item in value)
                return False

            changed = json.loads(full)
            self.assertTrue(alter_hash(changed["tools"]))
            receipt.write_bytes(
                (
                    json.dumps(
                        changed,
                        sort_keys=True,
                        ensure_ascii=False,
                        separators=(",", ":"),
                    )
                    + "\n"
                ).encode()
            )
            run(SOURCE, 2, "--replay", receipt)
            wrong = SOURCE.replace("if n < 0 => n", "if n < 0 => 0")
            self.assertNotEqual(wrong, SOURCE)
            _, failure = run(wrong, 3)
            self.assertEqual(failure["status"], "refuted")
            self.assertEqual(failure["authority"], "none")
            self.assertNotIn("failures", failure)
            _, explained = run(wrong, 3, "--explain")
            self.assertEqual(explained["receipt"], failure["receipt"])
            self.assertTrue(
                any(
                    f["id"] == "choice.step" and f["arguments"]
                    for f in explained["failures"]
                )
            )
            incomplete = SOURCE.replace("    ensures result == x\n", "", 1)
            _, partial = run(incomplete, 4)
            self.assertEqual(partial["status"], "incomplete")
            run(SOURCE, 2, solver=root / "missing-solver")
            run(SOURCE, 2, scratch=root / "missing-scratch")
            if os.name == "posix" and Path("/usr/bin/true").is_file():
                run(SOURCE, 2, solver="/usr/bin/true")
            quantified = """module ranges;
@id("ranges.identity") fn identity(x: i64) -> i64
    ensures forall i in 0..3: result + i >= result
{ x }
@id("app.main") fn main() -> i64 { 0 }
""".replace(
                "    ensures forall",
                "    requires x <= 9223372036854775805\n    ensures forall",
            )
            _, range_report = run(quantified, 0)
            self.assertEqual(range_report["status"], "proved")
            self.assertEqual(range_report["authority"], "none")
            run(SOURCE, 2, "--full", "--full")
            run(SOURCE, 2, "--unknown")
            run(SOURCE, 2, "--full", "--explain")
            bad_range = quantified.replace("result + i >= result", "i < 2")
            _, why = run(bad_range, 3, "--explain")
            fault = why["failures"][0]
            self.assertEqual(fault["index"], 2)
            self.assertEqual(fault["phase"], "ensures")
            self.assertIn("argument", fault)

    @unittest.skipUnless(
        os.name == "posix" and Path("/bin/sh").is_file(), "Unix shell required"
    )
    def test_solver_timeout_output_caps_and_cleanup(self):
        import shlex
        import time

        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            source, scratch = root / "input.spx", root / "scratch"
            source.write_text(SOURCE)
            scratch.mkdir()
            child_pid = root / "child.pid"
            parent_pid = root / "parent.pid"
            scripts = {
                "stall": f"echo $$ > {shlex.quote(str(parent_pid))}\nexec /bin/sleep 5\n",
                "held-pipe": f"/bin/sleep 5 &\necho $! > {shlex.quote(str(child_pid))}\nexit 0\n",
                "malformed": "printf 'not-json\\n'\n",
                "stderr-cap": "/usr/bin/head -c 65537 /dev/zero >&2\n",
                "stdout-cap": "/usr/bin/head -c 4194305 /dev/zero\n",
            }

            def alive(pid):
                try:
                    os.kill(pid, 0)
                    return True
                except ProcessLookupError:
                    return False

            for name, script in scripts.items():
                with self.subTest(stub=name):
                    stub = root / name
                    stub.write_text("#!/bin/sh\n" + script)
                    stub.chmod(0o700)
                    proc = subprocess.run(
                        [
                            COMPILER,
                            "verify",
                            "--contracts",
                            str(source),
                            "--solver",
                            str(stub),
                            "--scratch",
                            str(scratch),
                            "--timeout-ms",
                            "1500",
                            "--full",
                        ],
                        capture_output=True,
                        timeout=8,
                    )
                    self.assertEqual(proc.returncode, 2, (name, proc.stderr[-900:]))
                    self.assertEqual(proc.stdout, b"")
                    self.assertEqual(list(scratch.iterdir()), [])
                    pid_file = (
                        child_pid
                        if name == "held-pipe"
                        else parent_pid
                        if name == "stall"
                        else None
                    )
                    if pid_file is not None:
                        self.assertIn(b"deadline", proc.stderr)
                        self.assertTrue(pid_file.exists(), name)
                        pid = int(pid_file.read_text().strip())
                        deadline = time.monotonic() + 2
                        while alive(pid) and time.monotonic() < deadline:
                            time.sleep(0.02)
                        self.assertFalse(alive(pid), f"{name} left process {pid}")
            proc = subprocess.run(
                [
                    COMPILER,
                    "verify",
                    "--contracts",
                    str(source),
                    "--solver",
                    str(SOLVER),
                    "--scratch",
                    str(scratch),
                    "--timeout-ms",
                    "0",
                    "--full",
                ],
                capture_output=True,
                timeout=8,
            )
            self.assertEqual(proc.returncode, 2)
            self.assertEqual(proc.stdout, b"")
            self.assertEqual(list(scratch.iterdir()), [])


if __name__ == "__main__":
    unittest.main()
