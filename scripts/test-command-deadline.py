#!/usr/bin/env python3
"""Opt-in command-policy deadline, output and process cleanup checks.

SPX is the CLI under test. On Windows it must be semaprax-full, and the
containment case needs rustc on PATH to build its stalled compiler and host.
"""

import ctypes
import json
import os
from pathlib import Path
import shlex
import subprocess
import tempfile
import time
import unittest

SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")
ROOT = Path(__file__).resolve().parent.parent
ECHO = (ROOT / "tests/fixtures/command-policy/echo.spx").read_text()
POLICY = json.loads((ROOT / "tests/fixtures/command-policy/echo.json").read_text())
POLICY["calls"] = [
    {"function": "line.helper", "limits": {"stdout": {"min": 1, "max": 1}}}
]
CAPS = "process.stdin.read,process.stdout.write"
SECRET = b"private-deadline-payload"
NESTED = ECHO.replace("stdout_append(view)", "helper(view)").replace(
    '@id("line.run")',
    '@id("line.helper")\nfn helper(view: borrow Slice<u8>) -> usize uses { process.stdout.write } { stdout_append(view) }\n\n@id("line.run")',
)


WINDOWS = os.name == "nt"
# Compiling with the Microsoft linker can take longer than the Unix allowance.
SETTLES = "25000" if WINDOWS else "10000"
# Stands in for Clang or Node: records itself and a child, then stalls.
STALLED_TOOL = """
use std::process::{id, Command};
fn main() {
    if std::env::args().nth(1).as_deref() == Some("descendant") {
        std::thread::sleep(std::time::Duration::from_secs(120));
        return;
    }
    let root = std::path::Path::new(r#"@ROOT@"#);
    let this = std::env::current_exe().unwrap();
    let mut child = Command::new(this).arg("descendant").spawn().unwrap();
    std::fs::write(root.join("parent.pid"), id().to_string()).unwrap();
    std::fs::write(root.join("child.pid"), child.id().to_string()).unwrap();
    child.wait().unwrap();
}
"""


def write(path, text):
    # No newline translation: sources are the same bytes on every host.
    path.write_bytes(text.encode("utf-8"))


def alive(pid):
    if WINDOWS:
        # os.kill would end the process. Ask only for the right to wait.
        kernel = ctypes.WinDLL("kernel32")
        kernel.OpenProcess.restype = ctypes.c_void_p
        kernel.WaitForSingleObject.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
        kernel.CloseHandle.argtypes = [ctypes.c_void_p]
        handle = kernel.OpenProcess(0x00100000, False, pid)
        if not handle:
            return False
        try:
            return kernel.WaitForSingleObject(handle, 0) == 0x102
        finally:
            kernel.CloseHandle(handle)
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False


@unittest.skipUnless(
    os.name in ("posix", "nt")
    and SPX
    and Path(SPX).is_absolute()
    and TMPDIR
    and Path(TMPDIR).is_absolute(),
    "Unix or Windows and absolute SPX and TMPDIR required",
)
class CommandDeadline(unittest.TestCase):
    def test_nested_success_denial_and_deadline_input(self):
        with tempfile.TemporaryDirectory(
            prefix="command-deadline-", dir=TMPDIR
        ) as work:
            root = Path(work).resolve()
            source, policy = root / "app.spx", root / "policy.json"
            write(source, NESTED)
            policy.write_text(json.dumps(POLICY))

            def command(caps=CAPS, deadline="10000", *extra):
                return [
                    SPX,
                    "run",
                    str(source),
                    "--caps",
                    caps,
                    "--policy",
                    str(policy),
                    "--deadline-ms",
                    deadline,
                    *extra,
                ]

            modes = [(), ("--native",), ("--wasm",)]
            for mode in modes:
                out = subprocess.run(
                    command(CAPS, SETTLES, *mode),
                    input=SECRET,
                    cwd=root,
                    capture_output=True,
                    timeout=30,
                )
                self.assertEqual(out.returncode, 0, (mode, out.stdout, out.stderr))
                self.assertEqual(out.stdout, SECRET * 2)
                self.assertEqual(out.stderr, b"")
                denied = subprocess.run(
                    command("none", SETTLES, *mode),
                    input=SECRET,
                    cwd=root,
                    capture_output=True,
                    timeout=30,
                )
                self.assertEqual(
                    (denied.returncode, denied.stdout), (2, b""), denied.stderr
                )
                self.assertNotIn(SECRET, denied.stderr)
            # Each helper can write once. The shared parent permits only one
            # write across both calls and must discard the first write.
            limited = dict(POLICY, invocation={"stdout": {"max": 1}})
            policy.write_text(json.dumps(limited))
            result = subprocess.run(
                command(CAPS, "10000", "--json"),
                input=SECRET,
                cwd=root,
                capture_output=True,
                timeout=15,
            )
            self.assertEqual(result.returncode, 2, result.stderr)
            denied = json.loads(result.stdout)
            self.assertEqual(denied["outcome"], "budget_denied")
            self.assertEqual(
                denied["failure"],
                {
                    "kind": "maximum",
                    "effect": "process.stdout.write",
                    "used": 1,
                    "limit": 1,
                    "function": None,
                },
            )
            self.assertEqual(denied["stdout_bytes"], 0)
            self.assertNotIn(SECRET, result.stdout + result.stderr)
            limited = dict(POLICY, publication={"total": 1})
            policy.write_text(json.dumps(limited))
            result = subprocess.run(
                command(CAPS, "10000", "--json"),
                input=SECRET,
                cwd=root,
                capture_output=True,
                timeout=15,
            )
            self.assertEqual(result.returncode, 2, result.stderr)
            self.assertEqual(json.loads(result.stdout)["outcome"], "publication_denied")
            self.assertNotIn(SECRET, result.stdout + result.stderr)
            policy.write_text(json.dumps(POLICY))
            opaque = subprocess.run(
                command(
                    CAPS + ",process.args.read", "10000", "--", "--deadline-ms", "0"
                ),
                input=SECRET,
                cwd=root,
                capture_output=True,
                timeout=15,
            )
            self.assertEqual(
                (opaque.returncode, opaque.stdout), (0, SECRET * 2), opaque.stderr
            )
            for extra in [
                ("--deadline-ms", "2"),
                ("--policy-preview",),
                ("--record", "not-created"),
            ]:
                out = subprocess.run(
                    command(CAPS, "10000", *extra),
                    input=SECRET,
                    cwd=root,
                    capture_output=True,
                    timeout=10,
                )
                self.assertEqual((out.returncode, out.stdout), (2, b""), out.stderr)
                self.assertFalse((root / "not-created").exists())
            for bad in ("0", "300001", "-1", "01", "abc"):
                out = subprocess.run(
                    command(CAPS, bad),
                    input=SECRET,
                    cwd=root,
                    capture_output=True,
                    timeout=10,
                )
                self.assertEqual((out.returncode, out.stdout), (2, b""), out.stderr)
                self.assertNotIn(SECRET, out.stderr)

            # Keep stdin open after a prefix; EOF must not be required to fire the deadline.
            for json_mode in (False, True):
                args = command(CAPS, "500", *(["--json"] if json_mode else []))
                process = subprocess.Popen(
                    args,
                    cwd=root,
                    stdin=subprocess.PIPE,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.PIPE,
                )
                try:
                    process.stdin.write(SECRET)
                    process.stdin.flush()
                    process.wait(timeout=10)
                    process.stdin.close()
                    process.stdin = None
                    stdout, stderr = process.communicate(timeout=5)
                    self.assertEqual(process.returncode, 2)
                    self.assertNotIn(SECRET, stdout + stderr)
                    if json_mode:
                        self.assertEqual(stderr, b"")
                        self.assertEqual(
                            json.loads(stdout),
                            {
                                "schema": "semaprax.command-deadline.v1",
                                "status": "deadline_exceeded",
                                "deadline_ms": 500,
                            },
                        )
                    else:
                        self.assertEqual(stdout, b"")
                        self.assertIn(b"deadline exceeded", stderr)
                finally:
                    if process.poll() is None:
                        process.kill()
                        process.communicate(timeout=5)

    @unittest.skipUnless(WINDOWS and os.environ.get("SPX_PUBLIC"), "Windows public CLI")
    def test_public_windows_cli_refuses_before_reading_inputs(self):
        public = Path(os.environ["SPX_PUBLIC"])
        self.assertTrue(public.is_absolute() and public.is_file())
        out = subprocess.run(
            [str(public), "run", "missing.spx", "--caps", "none", "--policy",
             "missing.json", "--deadline-ms", "1000"],
            capture_output=True, timeout=15,
        )
        self.assertEqual((out.returncode, out.stdout), (2, b""), out.stderr)
        self.assertIn(b"require the semaprax-full toolchain CLI", out.stderr)

    @unittest.skipUnless(WINDOWS, "Windows job containment")
    def test_windows_job_ends_a_stalled_tool_and_its_child(self):
        with tempfile.TemporaryDirectory(
            prefix="command-deadline-job-", dir=TMPDIR
        ) as work:
            root = Path(work).resolve()
            write(root / "app.spx", NESTED)
            (root / "policy.json").write_text(json.dumps(POLICY))
            write(root / "stalled.rs", STALLED_TOOL.replace("@ROOT@", str(root)))
            tools = root / "tools"
            tools.mkdir()
            subprocess.run(
                ["rustc", "stalled.rs", "-o", str(tools / "node.exe")],
                cwd=root,
                check=True,
                timeout=120,
            )
            (tools / "clang.exe").write_bytes((tools / "node.exe").read_bytes())
            scratch = root / "scratch"
            scratch.mkdir()
            env = dict(
                os.environ, PATH=str(tools), TEMP=str(scratch), TMP=str(scratch)
            )
            records = [root / "parent.pid", root / "child.pid"]
            for mode, retained in (("--wasm", False), ("--native", True)):
                for record in records:
                    record.unlink(missing_ok=True)
                # Keep stdin at its end, so only the tool can stall the worker.
                out = subprocess.run(
                    [
                        SPX,
                        "run",
                        "app.spx",
                        "--caps",
                        CAPS,
                        "--policy",
                        "policy.json",
                        mode,
                        "--deadline-ms",
                        "6000",
                    ],
                    input=SECRET,
                    cwd=root,
                    env=env,
                    capture_output=True,
                    timeout=20,
                )
                self.assertEqual((out.returncode, out.stdout), (2, b""), out.stderr)
                self.assertIn(b"deadline exceeded", out.stderr)
                self.assertNotIn(b"termination unconfirmed", out.stderr)
                self.assertNotIn(SECRET, out.stderr)
                self.assertNotIn(str(root).encode(), out.stderr)
                self.assertEqual(b"scratch retained" in out.stderr, retained)
                # The supervisor settles the job before it reports.
                pids = [int(record.read_text()) for record in records]
                self.assertFalse(any(alive(pid) for pid in pids), (mode, pids))

    @unittest.skipIf(WINDOWS, "shell fixture")
    def test_native_interrupted_compiler_retains_unknown_scratch(self):
        with tempfile.TemporaryDirectory(
            prefix="deadline-scratch-", dir=TMPDIR
        ) as work:
            root = Path(work).resolve()
            (root / "app.spx").write_text(NESTED)
            (root / "policy.json").write_text(json.dumps(POLICY))
            compiler = root / "clang"
            compiler.write_text(
                '#!/bin/sh\nprintf x > "$TMPDIR/foreign"\nwhile :; do :; done\n'
            )
            compiler.chmod(0o700)
            environment = dict(
                os.environ,
                TMPDIR=str(root),
                PATH=str(root) + os.pathsep + "/usr/bin:/bin",
            )
            out = subprocess.run(
                [
                    SPX,
                    "run",
                    "app.spx",
                    "--caps",
                    CAPS,
                    "--policy",
                    "policy.json",
                    "--native",
                    "--deadline-ms",
                    "500",
                ],
                input=SECRET,
                cwd=root,
                env=environment,
                capture_output=True,
                timeout=10,
            )
            self.assertEqual((out.returncode, out.stdout), (2, b""), out.stderr)
            self.assertIn(b"deadline exceeded", out.stderr)
            self.assertIn(b"scratch retained", out.stderr)
            self.assertNotIn(str(root).encode(), out.stderr)
            owners = list(root.glob(".semaprax-native-*"))
            self.assertEqual(len(owners), 1)
            self.assertEqual((owners[0] / "foreign").read_bytes(), b"x")

    def test_buffered_prefix_is_not_released_on_long_nested_loop(self):
        slow = NESTED.replace(
            "{ stdout_append(view) }",
            """{
    let written = stdout_append(view);
    let mut i = 0;
    while i < 1000000000 {
        i = i + 1;
        i < 1000000000
    }
    written
}""",
        )
        self.assertNotEqual(slow, NESTED)
        with tempfile.TemporaryDirectory(
            prefix="command-deadline-loop-", dir=TMPDIR
        ) as work:
            root = Path(work).resolve()
            source, policy = root / "app.spx", root / "policy.json"
            write(source, slow)
            policy.write_text(json.dumps(POLICY))
            checked = subprocess.run(
                [SPX, "check", str(source)], cwd=root, capture_output=True, timeout=10
            )
            self.assertEqual(checked.returncode, 0, checked.stderr)
            out = subprocess.run(
                [
                    SPX,
                    "run",
                    str(source),
                    "--caps",
                    CAPS,
                    "--policy",
                    str(policy),
                    "--deadline-ms",
                    "500",
                    "--max-steps",
                    "160000000",
                ],
                input=SECRET,
                cwd=root,
                capture_output=True,
                timeout=10,
            )
            self.assertEqual((out.returncode, out.stdout), (2, b""), out.stderr)
            self.assertIn(b"deadline exceeded", out.stderr)
            self.assertNotIn(SECRET, out.stderr)

    @unittest.skipIf(WINDOWS, "shell fixture")
    def test_wasm_host_and_its_child_are_reaped(self):
        with tempfile.TemporaryDirectory(
            prefix="command-deadline-node-", dir=TMPDIR
        ) as work:
            root = Path(work).resolve()
            source, policy = root / "app.spx", root / "policy.json"
            source.write_text(NESTED)
            policy.write_text(json.dumps(POLICY))
            parent_pid, child_pid = root / "parent.pid", root / "child.pid"
            node = root / "node"
            node.write_text(
                "#!/bin/sh\necho $$ > "
                + shlex.quote(str(parent_pid))
                + "\n/bin/sleep 30 &\necho $! > "
                + shlex.quote(str(child_pid))
                + "\nwait\n"
            )
            node.chmod(0o700)
            env = dict(os.environ, PATH=str(root))
            out = subprocess.run(
                [
                    SPX,
                    "run",
                    str(source),
                    "--caps",
                    CAPS,
                    "--policy",
                    str(policy),
                    "--wasm",
                    "--deadline-ms",
                    "4000",
                ],
                input=SECRET,
                cwd=root,
                env=env,
                capture_output=True,
                timeout=12,
            )
            self.assertEqual((out.returncode, out.stdout), (2, b""), out.stderr)
            self.assertIn(b"deadline exceeded", out.stderr)
            self.assertNotIn(SECRET, out.stderr)
            self.assertTrue(
                parent_pid.exists() and child_pid.exists(), "mock Node was not started"
            )
            pids = [int(p.read_text().strip()) for p in (parent_pid, child_pid)]
            until = time.monotonic() + 2
            while time.monotonic() < until and any(alive(pid) for pid in pids):
                time.sleep(0.02)
            self.assertFalse(
                any(alive(pid) for pid in pids),
                f"deadline left child processes: {pids}",
            )


if __name__ == "__main__":
    unittest.main()
