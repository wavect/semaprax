"""Opt-in regression for offline contract verification with published v0.15.0.

Set SOLVER_TOOLS to the scripts/graph_review directory of the v0.15.0 source
release, plus SPX, PYTHON, WHEEL and WHEEL_SHA256. All paths are absolute.
See docs/SOLVER-RELEASE-015.md. The test needs macOS arm64, downloads nothing
and runs each release command in a sandbox that denies network access.
"""

import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest

SETUP = Path(__file__).resolve().parent / "solver_setup.py"
COMPILER = "80e32e311fda463f54b558dc3498d12a30eb2081d4eace413727276ab737936a"
PATHS = ("SPX", "SOLVER_TOOLS", "PYTHON", "WHEEL", "SOLVER_TEST_TMPDIR")
OFFLINE = (
    "/usr/bin/sandbox-exec",
    "-p",
    "(version 1)(allow default)(deny network*)",
)
CONNECT = "import socket; socket.create_connection(('127.0.0.1', 9), 1)"
GUARD = "if n < 0 => n"
# The compiler accepts this program, but the verifier has no model of output.
UNSUPPORTED = """module unsupported;

permit { process.stdout.write }

@id("unsupported.main")
fn main() -> i64
    uses { process.stdout.write }
{
    println("hello");
    0
}
"""


def sha256(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


@unittest.skipUnless(os.environ.get("SOLVER_TOOLS"), "set SOLVER_TOOLS to opt in")
class ReleaseTest(unittest.TestCase):
    def setUp(self):
        missing = [n for n in (*PATHS, "WHEEL_SHA256") if not os.environ.get(n)]
        self.assertFalse(missing, "set every release input")
        paths = [Path(os.environ[name]) for name in PATHS]
        self.assertTrue(all(p.is_absolute() for p in paths), "use absolute paths")
        self.spx, tools, self.python, self.wheel, temp_root = paths
        self.assertTrue(temp_root.is_dir(), "use an existing private external scratch parent")
        self.pin = os.environ["WHEEL_SHA256"]
        self.assertEqual(sha256(self.spx), COMPILER, "not the v0.15.0 compiler")

        temporary = tempfile.TemporaryDirectory(prefix="solver-release-015-", dir=temp_root)
        self.addCleanup(temporary.cleanup)
        self.work = Path(temporary.name).resolve()
        self.scratch = self.work / "scratch"
        self.scratch.mkdir(mode=0o700)
        # Only these files are available, so a checkout dependency would fail.
        self.tools = self.work / "tools"
        self.tools.mkdir(mode=0o700)
        for path in sorted([*tools.glob("*.py"), tools / "variant-contract.spx"]):
            if not path.name.startswith("._"):
                shutil.copyfile(path, self.tools / path.name)
        self.setup = self.work / "solver_setup.py"
        shutil.copyfile(SETUP, self.setup)

    def run_offline(self, *command, timeout=180):
        # A timed-out process and its ordinary children must not keep writing
        # to scratch or contribute a partial receipt to the caller.
        args = [*OFFLINE, *command]
        with subprocess.Popen(
            args, cwd=self.work, env={"TMPDIR": str(self.scratch)},
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
            stderr=subprocess.PIPE, start_new_session=True,
        ) as process:
            try:
                stdout, stderr = process.communicate(timeout=timeout)
            except subprocess.TimeoutExpired:
                try:
                    os.killpg(process.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                process.communicate(timeout=10)
                raise
            return subprocess.CompletedProcess(args, process.returncode, stdout, stderr)

    def diagnose(self, python, *args):
        result = self.run_offline(python, "-I", "-B", self.setup, *args)
        self.assertIn(result.returncode, (0, 2), result.stderr)
        report = json.loads(result.stdout)
        self.assertEqual(report["status"] == "ready", result.returncode == 0)
        self.assertEqual(report["proof_coverage"], "not_assessed")
        return report

    def refuse(self, code, python, *args):
        report = self.diagnose(python, *args)
        self.assertEqual(report["code"], code, report)
        self.assertTrue(report["next_action"])

    def verify(self, python, source, *extra, timeout=180):
        return self.run_offline(
            python, "-I", "-B", self.tools / "verify_contracts.py",
            "--compiler", self.spx, "--scratch", self.scratch,
            "--source", source, *extra, timeout=timeout,
        )

    def test_clean_offline_release(self):
        # Attempt loopback only inside the denying sandbox; never open a listener.
        blocked = self.run_offline(self.python, "-I", "-c", CONNECT)
        self.assertNotEqual(blocked.returncode, 0)
        self.assertIn(b"PermissionError", blocked.stderr)

        source = self.work / "choice.spx"
        shutil.copyfile(self.tools / "variant-contract.spx", source)

        # Without the solver there is a diagnosis and no verification report.
        bare = self.work / "bare"
        created = self.run_offline(
            self.python, "-I", "-m", "venv", "--without-pip", bare
        )
        self.assertEqual(created.returncode, 0, created.stderr)
        self.refuse("package_missing", bare / "bin/python", "check")
        absent = self.verify(bare / "bin/python", source)
        self.assertNotEqual(absent.returncode, 0)
        self.assertEqual(absent.stdout, b"")

        target = self.work / "solver"
        wrong = ("0" if self.pin[0] != "0" else "1") + self.pin[1:]
        self.refuse(
            "digest_mismatch", self.python, "install", self.wheel, wrong, target
        )
        self.assertFalse(target.exists())
        start = time.monotonic()
        report = self.diagnose(self.python, "install", self.wheel, self.pin, target)
        installed = time.monotonic() - start
        self.assertEqual(report["status"], "ready", report)
        size = sum(p.lstat().st_size for p in target.rglob("*") if p.is_file())
        solver = Path(report["solver_python"])
        report = self.diagnose(solver, "check")
        self.assertEqual(report["status"], "ready", report)
        self.assertEqual(report["wheel_sha256"], "sha256:" + self.pin)

        with self.assertRaises(subprocess.TimeoutExpired):
            self.verify(solver, source, timeout=0.001)
        self.assertFalse((self.work / "choice.json").exists())
        start = time.monotonic()
        proved = self.verify(solver, source)
        verified = time.monotonic() - start
        self.assertEqual(proved.returncode, 0, proved.stderr)
        report = json.loads(proved.stdout)
        self.assertEqual(report["status"], "proved")
        self.assertEqual(report["input"]["source"], "sha256:" + sha256(source))
        self.assertIn("choice.step", {row["id"] for row in report["functions"]})
        self.assertEqual({row["status"] for row in report["functions"]}, {"proved"})

        receipt = self.work / "choice.json"
        receipt.write_bytes(proved.stdout)
        replay = ("--verify", receipt, "--compact", "--max-bytes", "2048")
        compact = self.verify(solver, source, *replay)
        self.assertEqual(compact.returncode, 0, compact.stderr)
        self.assertLessEqual(len(compact.stdout), 2048)
        self.assertIsInstance(json.loads(compact.stdout), dict)

        # A changed body invalidates the receipt and has a real counterexample.
        text = source.read_text(encoding="utf-8")
        self.assertEqual(text.count(GUARD), 1)
        source.write_text(text.replace(GUARD, "if n < 0 => 0"), encoding="utf-8")
        stale = self.verify(solver, source, *replay)
        self.assertEqual((stale.returncode, stale.stdout), (2, b""), stale.stderr)
        refuted = self.verify(solver, source)
        self.assertEqual(refuted.returncode, 3, refuted.stderr)
        report = json.loads(refuted.stdout)
        self.assertEqual(report["status"], "refuted")
        step = next(r for r in report["functions"] if r["id"] == "choice.step")
        failure = next(o for o in step["obligations"] if o["status"] == "refuted")
        self.assertEqual(failure["phase"], "ensures")
        self.assertLess(int(failure["args"][0]), 0)
        self.assertTrue(failure["replay"], "the counterexample was not replayed")

        # A ready solver must not turn an unsupported program into a proof.
        unsupported = self.work / "unsupported.spx"
        unsupported.write_text(UNSUPPORTED, encoding="utf-8")
        checked = self.run_offline(self.spx, "check", unsupported)
        self.assertEqual(checked.returncode, 0, checked.stderr)
        result = self.verify(solver, unsupported)
        self.assertIn(result.returncode, (2, 4), result.stderr)
        if result.stdout:
            self.assertEqual(json.loads(result.stdout)["status"], "incomplete")

        site = target / "lib/python3.13/site-packages"
        module = site / "z3/z3.py"
        original = module.read_bytes()
        module.write_bytes(original + b"\n# drift\n")
        self.refuse("package_changed", solver, "check")
        module.write_bytes(original)
        metadata = site / "z3_solver-5.5.0.0.dist-info/METADATA"
        original = metadata.read_bytes()
        self.assertEqual(original.count(b"\nVersion: 5.5.0.0\n"), 1)
        metadata.write_bytes(
            original.replace(b"\nVersion: 5.5.0.0\n", b"\nVersion: 5.4.0.0\n")
        )
        self.refuse("version_mismatch", solver, "check")

        for name in ("verify_contracts.py", "variant-contract.spx"):
            print(f"{name}: sha256:{sha256(self.tools / name)}", file=sys.stderr)
        print(f"solver_setup.py: sha256:{sha256(self.setup)}", file=sys.stderr)
        print(f"install: {installed:.2f} s, {size} bytes", file=sys.stderr)
        print(f"verify: {verified:.2f} s", file=sys.stderr)


if __name__ == "__main__":
    unittest.main()
