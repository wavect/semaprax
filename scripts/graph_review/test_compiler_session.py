"""Opt-in bounded compiler contract session and standalone receipt parity."""

import hashlib
import json
import os
from pathlib import Path
import queue
import shlex
import shutil
import subprocess
import threading
import time
import tempfile
import unittest

SPX = os.environ.get("SPX", "")
PY = os.environ.get("PY", "")
TMPDIR = os.environ.get("TMPDIR", "")
SOURCE = """module session;
@id("session.identity") fn identity(x:i64)->i64 ensures result == x { x }
@id("session.main") fn main()->i64 ensures result == 0 { identity(0) }
"""


def binding(data):
    return b"sha256:" + hashlib.sha256(data).hexdigest().encode("ascii") + b"\n"


def line_with_deadline(stream, timeout=45):
    channel = queue.Queue(maxsize=1)
    thread = threading.Thread(
        target=lambda: channel.put(stream.readline()), daemon=True
    )
    thread.start()
    try:
        return channel.get(timeout=timeout)
    except queue.Empty as error:
        raise AssertionError("session did not return a bounded reply") from error


@unittest.skipUnless(
    all(p and Path(p).is_absolute() for p in (SPX, PY, TMPDIR)),
    "absolute SPX, PY with z3, and TMPDIR required",
)
class CompilerSession(unittest.TestCase):
    def test_edit_sequence_matches_fresh_standalone_receipts(self):
        with tempfile.TemporaryDirectory(
            prefix="compiler-session-", dir=TMPDIR
        ) as work:
            root = Path(work).resolve()
            source, scratch = root / "input.spx", root / "scratch"
            scratch.mkdir()
            common = [
                SPX,
                "verify",
                "--contracts",
                str(source),
                "--solver",
                PY,
                "--scratch",
                str(scratch),
                "--full",
            ]
            good = SOURCE.encode()
            broken = SOURCE.replace("{ x }", "{ 0 }").encode()
            repaired = SOURCE.replace("{ x }", "{ x + 0 }").encode()
            source.write_bytes(good)
            process = subprocess.Popen(
                [*common, "--session", "--timeout-ms", "2000"],
                cwd=root,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            )
            try:
                for data, code, status in [
                    (good, 0, "proved"),
                    (broken, 3, "refuted"),
                    (repaired, 0, "proved"),
                ]:
                    source.write_bytes(data)
                    cold = subprocess.run(
                        common, cwd=root, capture_output=True, timeout=120
                    )
                    self.assertEqual(cold.returncode, code, (cold.stdout, cold.stderr))
                    self.assertEqual(json.loads(cold.stdout)["status"], status)
                    process.stdin.write(binding(data))
                    process.stdin.flush()
                    wire = line_with_deadline(process.stdout)
                    self.assertEqual(wire, cold.stdout)
                    self.assertTrue(wire.endswith(b"\n"))
                process.stdin.close()
                process.stdin = None
                remaining, errors = process.communicate(timeout=10)
                self.assertEqual((process.returncode, remaining), (0, b""), errors)
                self.assertEqual(list(scratch.iterdir()), [])
            finally:
                if process.poll() is None:
                    process.kill()
                    process.communicate(timeout=10)

    def test_idle_deadline_stops_worker_and_removes_scratch(self):
        with tempfile.TemporaryDirectory(
            prefix="compiler-session-idle-", dir=TMPDIR
        ) as work:
            root = Path(work).resolve()
            source, scratch = root / "input.spx", root / "scratch"
            source.write_text(SOURCE)
            scratch.mkdir()
            command = [
                SPX,
                "verify",
                "--contracts",
                str(source),
                "--solver",
                PY,
                "--scratch",
                str(scratch),
                "--session",
                "--full",
                "--timeout-ms",
                "3000",
            ]
            process = subprocess.Popen(
                command,
                cwd=root,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            )
            try:
                process.stdin.write(binding(source.read_bytes()))
                process.stdin.flush()
                first = line_with_deadline(process.stdout)
                self.assertEqual(json.loads(first)["status"], "proved")
                self.assertTrue(
                    list(scratch.iterdir()),
                    "worker scratch must exist during the session",
                )
                # Leave the input pipe open: the idle deadline, not EOF, stops the worker.
                process.wait(timeout=10)
                process.stdin.close()
                process.stdin = None
                remaining, errors = process.communicate(timeout=5)
                self.assertEqual((process.returncode, remaining), (2, b""), errors)
                self.assertIn(b"deadline", errors.lower())
                self.assertEqual(list(scratch.iterdir()), [])
            finally:
                if process.poll() is None:
                    process.kill()
                    process.communicate(timeout=10)

    def test_disposable_compiler_same_size_and_timestamp_drift_is_refused(self):
        with tempfile.TemporaryDirectory(
            prefix="compiler-session-binary-", dir=TMPDIR
        ) as work:
            root = Path(work).resolve()
            source, scratch = root / "input.spx", root / "scratch"
            source.write_text(SOURCE)
            scratch.mkdir()
            compiler = root / "compiler"
            replacement = root / "compiler-changed"
            shutil.copy2(SPX, compiler)
            command = [
                str(compiler),
                "verify",
                "--contracts",
                str(source),
                "--solver",
                PY,
                "--scratch",
                str(scratch),
                "--session",
                "--full",
                "--timeout-ms",
                "10000",
            ]
            process = subprocess.Popen(
                command,
                cwd=root,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            )
            try:
                request = binding(source.read_bytes())
                process.stdin.write(request)
                process.stdin.flush()
                self.assertEqual(
                    json.loads(line_with_deadline(process.stdout))["status"], "proved"
                )
                before = compiler.stat()
                with compiler.open("rb") as stream:
                    original_hash = hashlib.file_digest(stream, "sha256").digest()
                shutil.copy2(compiler, replacement)
                with replacement.open("r+b") as stream:
                    stream.seek(-1, os.SEEK_END)
                    byte = stream.read(1)
                    self.assertEqual(len(byte), 1)
                    stream.seek(-1, os.SEEK_END)
                    stream.write(bytes([byte[0] ^ 1]))
                os.utime(replacement, ns=(before.st_atime_ns, before.st_mtime_ns))
                self.assertEqual(replacement.stat().st_size, before.st_size)
                self.assertEqual(replacement.stat().st_mtime_ns, before.st_mtime_ns)
                with replacement.open("rb") as stream:
                    self.assertNotEqual(
                        hashlib.file_digest(stream, "sha256").digest(), original_hash
                    )
                # Replace only the disposable path; never write the original SPX.
                os.replace(replacement, compiler)
                remaining, errors = process.communicate(input=request, timeout=15)
                self.assertEqual((process.returncode, remaining), (2, b""), errors)
                self.assertEqual(list(scratch.iterdir()), [])
            finally:
                if process.poll() is None:
                    process.kill()
                    process.communicate(timeout=10)

    def test_worker_stops_on_same_size_helper_drift(self):
        with tempfile.TemporaryDirectory(
            prefix="compiler-session-drift-", dir=TMPDIR
        ) as work:
            root = Path(work)
            source, scratch = root / "input.spx", root / "scratch"
            source.write_text(SOURCE)
            scratch.mkdir()
            command = [
                SPX,
                "verify",
                "--contracts",
                source,
                "--solver",
                PY,
                "--scratch",
                scratch,
                "--session",
                "--full",
                "--timeout-ms",
                "10000",
            ]
            process = subprocess.Popen(
                command,
                cwd=root,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            )
            try:
                request = binding(source.read_bytes())
                process.stdin.write(request)
                process.stdin.flush()
                self.assertEqual(
                    json.loads(line_with_deadline(process.stdout))["status"], "proved"
                )
                # Simulate drift inside the private bundle without changing the
                # file length, mtime or the loaded Python implementation.
                [worker] = scratch.glob(".spx-verify-*/verifier.bundle")
                self.assertEqual(list(worker.parent.glob("*.py")), [])
                info = worker.stat()
                data = worker.read_bytes()
                self.assertTrue(data.endswith(b"\n"))
                worker.write_bytes(data[:-1] + b" ")
                os.utime(worker, ns=(info.st_atime_ns, info.st_mtime_ns))
                remaining, errors = process.communicate(input=request, timeout=15)
                self.assertEqual((process.returncode, remaining), (2, b""), errors)
                self.assertEqual(list(scratch.iterdir()), [])
            finally:
                if process.poll() is None:
                    process.kill()
                    process.communicate(timeout=10)

    def test_malformed_and_stale_frames_fail_without_reply(self):
        with tempfile.TemporaryDirectory(
            prefix="compiler-session-invalid-", dir=TMPDIR
        ) as work:
            root = Path(work).resolve()
            source, scratch = root / "input.spx", root / "scratch"
            source.write_text(SOURCE)
            scratch.mkdir()
            command = [
                SPX,
                "verify",
                "--contracts",
                str(source),
                "--solver",
                PY,
                "--scratch",
                str(scratch),
                "--session",
                "--full",
                "--timeout-ms",
                "2000",
            ]
            malformed = [
                b"sha256:" + b"0" * 64 + b"\n",
                b"sha256:" + b"A" * 64 + b"\n",
                b"sha256:" + b"0" * 63 + b"\n",
                b"sha256:" + b"0" * 64,
                b"sha256:" + b"0" * 64 + b" \n",
                b"\xff\n",
                b"\n",
            ]
            for frame in malformed:
                with self.subTest(frame=frame):
                    result = subprocess.run(
                        command, input=frame, cwd=root, capture_output=True, timeout=10
                    )
                    self.assertEqual(
                        (result.returncode, result.stdout), (2, b""), result.stderr
                    )
                    self.assertEqual(list(scratch.iterdir()), [])

    def test_request_count_is_bounded_at_32(self):
        with tempfile.TemporaryDirectory(
            prefix="compiler-session-cap-", dir=TMPDIR
        ) as work:
            root = Path(work).resolve()
            source, scratch = root / "input.spx", root / "scratch"
            source.write_text(SOURCE)
            scratch.mkdir()
            command = [
                SPX,
                "verify",
                "--contracts",
                str(source),
                "--solver",
                PY,
                "--scratch",
                str(scratch),
                "--session",
                "--full",
                "--timeout-ms",
                "2000",
            ]
            process = subprocess.Popen(
                command,
                cwd=root,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            )
            try:
                request = binding(source.read_bytes())
                for _ in range(32):
                    process.stdin.write(request)
                    process.stdin.flush()
                    self.assertEqual(
                        json.loads(line_with_deadline(process.stdout))["status"],
                        "proved",
                    )
                process.stdin.write(request)
                process.stdin.close()
                process.stdin = None
                remaining, errors = process.communicate(timeout=10)
                self.assertEqual((process.returncode, remaining), (2, b""), errors)
                self.assertEqual(list(scratch.iterdir()), [])
            finally:
                if process.poll() is None:
                    process.kill()
                    process.communicate(timeout=10)

    @unittest.skipUnless(os.name == "posix", "requires executable POSIX helper")
    def test_stalled_helper_is_reaped_without_partial_output(self):
        with tempfile.TemporaryDirectory(
            prefix="compiler-session-timeout-", dir=TMPDIR
        ) as work:
            root = Path(work).resolve()
            source, scratch = root / "input.spx", root / "scratch"
            source.write_text(SOURCE)
            scratch.mkdir()
            pidfile = root / "pid"
            helper = root / "stall"
            helper.write_text(
                "#!/bin/sh\necho $$ > "
                + shlex.quote(str(pidfile))
                + "\nexec /bin/sleep 8\n"
            )
            helper.chmod(0o700)
            result = subprocess.run(
                [
                    SPX,
                    "verify",
                    "--contracts",
                    str(source),
                    "--solver",
                    str(helper),
                    "--scratch",
                    str(scratch),
                    "--session",
                    "--full",
                    "--timeout-ms",
                    "2000",
                ],
                input=binding(source.read_bytes()),
                cwd=root,
                capture_output=True,
                timeout=10,
            )
            self.assertEqual(
                (result.returncode, result.stdout), (2, b""), result.stderr
            )
            self.assertEqual(list(scratch.iterdir()), [])
            self.assertTrue(pidfile.exists())
            pid = int(pidfile.read_text().strip())
            deadline = time.monotonic() + 2
            while time.monotonic() < deadline:
                try:
                    os.kill(pid, 0)
                except ProcessLookupError:
                    break
                time.sleep(0.02)
            else:
                self.fail(f"stalled helper {pid} survived the session deadline")


if __name__ == "__main__":
    unittest.main()
