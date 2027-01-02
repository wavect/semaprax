"""Solver setup regressions.

The refusal tests need only CPython 3.11 or newer. Set SPX for the command
tests. Set SPX, PYTHON, WHEEL and WHEEL_SHA256 for the real installation on
macOS arm64. No test downloads anything.
"""

import base64
import hashlib
import importlib.util
import io
import json
import os
import shutil
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest
from unittest import mock
import venv
import zipfile

HERE = Path(__file__).resolve().parent
SCRIPT = HERE / "solver_setup.py"
SPEC = importlib.util.spec_from_file_location("solver_setup", SCRIPT)
setup = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(setup)

SPX = os.environ.get("SPX")
REAL = [os.environ.get(n) for n in ("SPX", "PYTHON", "WHEEL", "WHEEL_SHA256")]
HOST = dict(
    implementation="CPython", python="3.13", system="darwin", machine="arm64", macos="15.2"
)
PROGRAM = """module solver;
@id("solver.pick") fn pick(x:i64)->i64
    requires x >= 0
    ensures result == x
{ x }
@id("solver.main") fn main()->i64 ensures result == 0 { 0 }
"""


def wheel(*, version=setup.PACKAGE, tag="macosx_13_0_arm64", extra=(), tamper=None):
    dist = f"z3_solver-{version}.dist-info/"
    files = {
        "z3/__init__.py": b"raise ImportError('synthetic solver')\n",
        "z3/lib/libz3.dylib": b"synthetic",
        f"z3_solver-{version}.data/data/bin/z3": b"synthetic tool",
        dist + "METADATA": f"Name: z3-solver\nVersion: {version}\n\n".encode(),
        dist + "WHEEL": f"Wheel-Version: 1.0\nTag: py3-none-{tag}\n".encode(),
        **dict(extra),
    }
    record = ""
    for name, data in files.items():
        digest = base64.urlsafe_b64encode(hashlib.sha256(data).digest()).decode()
        record += f"{name},sha256={digest.rstrip('=')},{len(data)}\n"
    files[dist + "RECORD"] = (record + dist + "RECORD,,\n").encode()
    if tamper:
        files[tamper] = b"changed"
    output = io.BytesIO()
    with zipfile.ZipFile(output, "w") as archive:
        for name, data in files.items():
            archive.writestr(name, data)
    return output.getvalue()


class SetupTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix="solver-setup-")
        self.addCleanup(temporary.cleanup)
        self.work = Path(temporary.name).resolve()

    def refuses(self, code, function, *args):
        with self.assertRaises(setup.Refusal) as caught:
            function(*args)
        self.assertEqual(caught.exception.code, code)
        self.assertIn(code, setup.NEXT)

    def inspect(self, data):
        return setup.inspect_wheel(zipfile.ZipFile(io.BytesIO(data)), "15.2")

    def install(self, data, target, pin=None):
        path = self.work / "solver.whl"
        path.write_bytes(data)
        with (
            mock.patch.object(setup, "host", return_value=HOST),
            mock.patch.object(setup, "INSTALL_PYTHON", sys.version_info[:2]),
        ):
            return setup.install(path, pin or hashlib.sha256(data).hexdigest(), target)

    def test_wheel_admission(self):
        names = {member.filename for member in self.inspect(wheel())}
        self.assertIn("z3/lib/libz3.dylib", names)
        self.assertFalse(any(name.startswith(setup.DATA) for name in names))
        for code, data in (
            ("wheel_invalid", wheel(tamper="z3/lib/libz3.dylib")),
            ("wheel_invalid", wheel(tamper="z3/unlisted.py")),
            ("wheel_invalid", wheel(extra={"../escape.py": b""})),
            ("wheel_invalid", wheel(extra={"z3/../../escape.py": b""})),
            ("wheel_invalid", wheel(extra={"Z3/__init__.py": b""})),
            ("wheel_invalid", wheel(extra={"startup.pth": b"import os"})),
            ("wheel_incompatible", wheel(version="0.0.0.0")),
            ("wheel_incompatible", wheel(tag="macosx_13_0_x86_64")),
            ("wheel_incompatible", wheel(tag="manylinux_2_17_aarch64")),
            ("wheel_incompatible", wheel(tag="macosx_99_0_arm64")),
        ):
            with self.subTest(code=code):
                self.refuses(code, self.inspect, data)

    def test_pin_and_path(self):
        path = self.work / "solver.whl"
        path.write_bytes(b"wheel")
        pin = hashlib.sha256(b"wheel").hexdigest()
        self.assertEqual(setup.read_wheel(path, pin), b"wheel")
        self.refuses("digest_mismatch", setup.read_wheel, path, "0" * 64)
        self.refuses("digest_invalid", setup.read_wheel, path, pin.upper() + "0")
        self.refuses("wheel_unavailable", setup.read_wheel, Path("solver.whl"), pin)
        self.refuses("wheel_unavailable", setup.read_wheel, self.work / "none", pin)
        if hasattr(os, "O_NOFOLLOW"):
            (self.work / "link").symlink_to(path)
            self.refuses("wheel_unavailable", setup.read_wheel, self.work / "link", pin)

    def test_other_platform(self):
        target = self.work / "solver"
        for change in (dict(system="linux"), dict(machine="x86_64")):
            with mock.patch.object(setup, "host", return_value={**HOST, **change}):
                self.refuses(
                    "platform_unsupported", setup.install, self.work / "x", "", target
                )
        self.assertFalse(target.exists())

    @unittest.skipIf(os.name == "nt", "POSIX environment layout")
    def test_failed_install_preserves_unfinished_environment(self):
        target = self.work / "solver"
        self.refuses("digest_mismatch", self.install, wheel(), target, "0" * 64)
        self.assertFalse(target.exists())
        # The files match RECORD, but this package cannot load a solver.
        self.refuses("library_unavailable", self.install, wheel(), target)
        self.assertTrue(target.is_dir())
        shutil.rmtree(target)
        target.mkdir()
        (target / "keep").write_text("mine")
        self.refuses("target_unavailable", self.install, wheel(), target)
        self.assertEqual((target / "keep").read_text(), "mine")

    @unittest.skipIf(os.name == "nt", "POSIX environment layout")
    def test_missing_package(self):
        target = self.work / "bare"
        venv.EnvBuilder(symlinks=True, with_pip=False).create(target)
        python = target / "bin/python"
        commands = [[python, "-I", "-B", SCRIPT, "check"]]
        if SPX:
            commands.append([SPX, "verify", "--check-solver", python])
        for command in commands:
            result = subprocess.run(command, capture_output=True, timeout=90)
            self.assertEqual(result.returncode, 2, result.stderr)
            report = json.loads(result.stdout)
            self.assertEqual(report["code"], "package_missing")
            self.assertEqual(report["proof_coverage"], "not_assessed")
            self.assertTrue(report["next_action"])


def semaprax(*args):
    result = subprocess.run([SPX, "verify", *args], capture_output=True, timeout=330)
    return result.returncode, result.stdout


@unittest.skipUnless(SPX, "set SPX")
class CommandTests(unittest.TestCase):
    def test_unusable_python(self):
        for python in ("python3", "/nonexistent/python"):
            code, output = semaprax("--check-solver", python)
            self.assertEqual((code, json.loads(output)["code"]), (2, "python_missing"))
        # The compiler itself is an executable that is not Python.
        code, output = semaprax("--check-solver", str(Path(SPX).resolve()))
        self.assertEqual((code, json.loads(output)["code"]), (2, "python_failed"))

    def test_pin_is_required(self):
        self.assertEqual(semaprax("--install-solver", "/w", "--out", "/o"), (2, b""))


@unittest.skipUnless(all(REAL), "set SPX, PYTHON, WHEEL and WHEEL_SHA256")
class ReleaseTests(unittest.TestCase):
    def test_install_prove_refute_and_drift(self):
        _, python, archive, pin = REAL
        with tempfile.TemporaryDirectory(prefix="solver-release-") as directory:
            work = Path(directory).resolve()
            target = work / "solver"
            options = ("--install-solver", archive, "--sha256")
            tail = ("--python", python, "--out", str(target))
            wrong = ("0" if pin[0] != "0" else "1") + pin[1:]
            code, output = semaprax(*options, wrong, *tail)
            self.assertEqual((code, json.loads(output)["code"]), (2, "digest_mismatch"))
            self.assertFalse(target.exists())

            start = time.monotonic()
            code, output = semaprax(*options, pin, *tail)
            elapsed = time.monotonic() - start
            self.assertEqual(code, 0, output)
            solver = json.loads(output)["solver_python"]
            size = sum(p.lstat().st_size for p in target.rglob("*") if p.is_file())
            print(f"\ninstall: {elapsed:.2f} s, {size} bytes", file=sys.stderr)
            code, output = semaprax("--check-solver", solver)
            self.assertEqual(code, 0, output)
            self.assertEqual(json.loads(output)["wheel_sha256"], "sha256:" + pin)

            source, receipt = work / "pick.spx", work / "receipt.json"
            source.write_text(PROGRAM)
            verify = ("--contracts", str(source), "--solver", solver, "--scratch", directory)
            start = time.monotonic()
            code, output = semaprax(*verify, "--full")
            print(f"verify: {time.monotonic() - start:.2f} s", file=sys.stderr)
            self.assertEqual((code, json.loads(output)["status"]), (0, "proved"))
            receipt.write_bytes(output)
            self.assertEqual(semaprax(*verify, "--replay", str(receipt))[0], 0)
            self.assertEqual(semaprax(*verify, "--timeout-ms", "1"), (2, b""))
            source.write_text(PROGRAM.replace("{ x }", "{ 0 }"))
            self.assertEqual(semaprax(*verify, "--replay", str(receipt))[0], 2)
            code, output = semaprax(*verify, "--explain")
            self.assertEqual((code, json.loads(output)["status"]), (3, "refuted"))

            package = next(target.glob("lib/python*/site-packages/z3/z3.py"))
            with package.open("a") as stream:
                stream.write("\n# drift\n")
            code, output = semaprax("--check-solver", solver)
            self.assertEqual((code, json.loads(output)["code"]), (2, "package_changed"))


if __name__ == "__main__":
    unittest.main()
