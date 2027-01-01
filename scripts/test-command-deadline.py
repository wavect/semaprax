#!/usr/bin/env python3
"""Opt-in Unix command-policy deadline, output and process cleanup checks."""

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


def alive(pid):
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False


@unittest.skipUnless(
    os.name == "posix"
    and SPX
    and Path(SPX).is_absolute()
    and TMPDIR
    and Path(TMPDIR).is_absolute(),
    "Unix and absolute SPX and TMPDIR required",
)
class CommandDeadline(unittest.TestCase):
    def test_nested_success_denial_and_deadline_input(self):
        with tempfile.TemporaryDirectory(
            prefix="command-deadline-", dir=TMPDIR
        ) as work:
            root = Path(work).resolve()
            source, policy = root / "app.spx", root / "policy.json"
            source.write_text(NESTED)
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
                    command(CAPS, "10000", *mode),
                    input=SECRET,
                    cwd=root,
                    capture_output=True,
                    timeout=30,
                )
                self.assertEqual(out.returncode, 0, (mode, out.stdout, out.stderr))
                self.assertEqual(out.stdout, SECRET * 2)
                self.assertEqual(out.stderr, b"")
                denied = subprocess.run(
                    command("none", "10000", *mode),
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
            source.write_text(slow)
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
