"""Black-box tests for the isolated execution runner.

They need Apple silicon, a running Apple container service, the pinned image
already installed, and two environment variables:

  SEMAPRAX_GUEST_COMPILER  absolute path of the pinned Linux aarch64 compiler
  TMPDIR                   existing directory for private scratch directories

Missing provisioning fails the tests. The cancellation probe inspects only its
own VM. Other tests observe the teardown receipt and the scratch directory.
"""

import hashlib
import json
import os
import re
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

RUNNER = Path(__file__).resolve().with_name("run.py")
COMPILER_SHA256 = "c24f9f39038707d135a8d51ad8327ba696d71b5098b030a4d5a3d8945b6bc96b"
IMAGE_DIGEST = "sha256:5e2bdb1b0d542d5039cffb8181c65930093949194a65c365dfb1b0fe13a4fa5b"
MAX_SOURCE_BYTES = 65_536
MAX_RECEIPT_BYTES = 4_096
TEARDOWN_SECONDS = 60

FIELDS = {
    "schema",
    "operation",
    "source_sha256",
    "compiler_sha256",
    "image",
    "removed",
    "status",
    "code",
    "value",
}
EXIT_CODES = {"ok": 0, "refused": 1, "error": 2}
CODE = re.compile(r"SPX-[A-Z]{1,3}[0-9]{3}|[A-Z][A-Z0-9_]{0,63}")
REVISION = re.compile(r"sha256:[0-9a-f]{64}")

# Appears in sources and in the host environment; must never be echoed.
CANARY = "canary_7f3a91"

VALID = b'module sample.calc;\n@id("app.main") fn main() -> i64 { 6 * 7 }\n'
VALID_REVISION = (
    "sha256:fcb6d2030bdf93b71f37fe567388f8b5d6cb14fb885d9c8e41ecda14207c0ffa"
)
NEGATIVE = b'module sample.negative;\n@id("app.main") fn main() -> i64 { 3 - 10 }\n'
INVALID = f"""module sample.invalid;
@id("app.main") fn main() -> i64 {{
    let {CANARY} = 0;
    {CANARY} = {CANARY} + 1;
    {CANARY}
}}
""".encode()
UNPERMITTED_EFFECT = f"""module sample.unpermitted;
@id("app.main") fn main() -> i64
    uses {{ clock.read }}
{{
    let {CANARY} = 1;
    {CANARY}
}}
""".encode()
DECLARED_EFFECT = f"""module sample.effect;
permit {{ clock.read }}
@id("app.main") fn main() -> i64
    uses {{ clock.read }}
{{
    let {CANARY} = clock_read();
    {CANARY}
}}
""".encode()


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def unique_object(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("duplicate receipt member")
    return result


class RunnerTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        compiler = os.environ.get("SEMAPRAX_GUEST_COMPILER", "")
        parent = os.environ.get("TMPDIR", "")
        if not os.path.isabs(compiler) or not os.path.isabs(parent):
            raise RuntimeError("set absolute SEMAPRAX_GUEST_COMPILER and TMPDIR")
        cls.compiler = compiler
        cls.scratch_parent = os.path.realpath(parent)
        with open(compiler, "rb") as handle:
            actual = hashlib.file_digest(handle, "sha256").hexdigest()
        if actual != COMPILER_SHA256:
            raise RuntimeError("SEMAPRAX_GUEST_COMPILER is not the pinned release")

    def setUp(self):
        # mkdtemp creates the directory with mode 0700, owned by this user.
        temporary = tempfile.TemporaryDirectory(
            prefix="spx-isolated-test-",
            dir=self.scratch_parent,
            ignore_cleanup_errors=True,
        )
        self.addCleanup(temporary.cleanup)
        self.scratch = Path(temporary.name)

    def start(self, operation, source_sha256, compiler_sha256, timeout):
        return subprocess.Popen(
            [
                sys.executable,
                "-I",
                "-B",
                str(RUNNER),
                "--compiler",
                self.compiler,
                "--scratch",
                str(self.scratch),
                "--operation",
                operation,
                "--source-sha256",
                source_sha256,
                "--compiler-sha256",
                compiler_sha256,
                "--timeout",
                str(timeout),
            ],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            env={**os.environ, "SPX_TEST_SECRET": CANARY},
        )

    def finish(self, process, source, timeout):
        try:
            return process.communicate(source, timeout=timeout + TEARDOWN_SECONDS)
        except subprocess.TimeoutExpired:
            # Ask for cleanup first: killing the host outright could leak its VM.
            process.send_signal(signal.SIGINT)
            try:
                process.communicate(timeout=TEARDOWN_SECONDS)
            except subprocess.TimeoutExpired:
                process.kill()
                process.communicate()
            self.fail("runner exceeded its wall budget and teardown allowance")

    def request(
        self,
        operation,
        source,
        *,
        source_sha256=None,
        compiler_sha256=COMPILER_SHA256,
        timeout=30,
    ):
        declared = source_sha256 or sha256(source)
        process = self.start(operation, declared, compiler_sha256, timeout)
        stdout, stderr = self.finish(process, source, timeout)
        return self.receipt(
            process.returncode,
            stdout,
            stderr,
            operation,
            {declared, sha256(source)},
            {compiler_sha256, COMPILER_SHA256},
        )

    def receipt(self, exit_code, stdout, stderr, operation, sources, compilers):
        """Check what every receipt promises, then return it."""
        for stream in (stdout, stderr):
            self.assertLessEqual(len(stream), MAX_RECEIPT_BYTES)
            self.assertNotIn(CANARY.encode(), stream)
        self.assertEqual(len(stdout.splitlines()), 1, (stdout, stderr))
        receipt = json.loads(stdout, object_pairs_hook=unique_object)
        self.assertEqual(receipt["schema"], "semaprax.isolated.v1")
        self.assertEqual(receipt["operation"], operation)
        # On a digest mismatch either the declared or the actual digest is fair.
        self.assertIn(receipt["source_sha256"], sources)
        self.assertIn(receipt["compiler_sha256"], compilers)
        self.assertEqual(IMAGE_DIGEST, receipt["image"])
        self.assertIs(type(receipt["removed"]), bool)
        self.assertIn(receipt["status"], EXIT_CODES)
        self.assertEqual(exit_code, EXIT_CODES[receipt["status"]], receipt)
        if receipt["status"] == "ok":
            self.assertEqual(set(receipt), FIELDS | {"revision"})
            self.assertIsNone(receipt["code"])
            self.assertRegex(receipt["revision"], rf"\A{REVISION.pattern}\Z")
        else:
            self.assertEqual(set(receipt), FIELDS)
            self.assertIsNone(receipt["value"])
            self.assertIsInstance(receipt["code"], str)
            self.assertIsNotNone(CODE.fullmatch(receipt["code"]), receipt)
        self.assertEqual(list(self.scratch.iterdir()), [], "scratch not cleaned")
        return receipt

    def assert_ran(self, receipt, status):
        self.assertEqual(receipt["status"], status, receipt)
        self.assertIs(receipt["removed"], True, receipt)

    def test_check_accepts_valid_source(self):
        receipt = self.request("check", VALID)
        self.assert_ran(receipt, "ok")
        self.assertIsNone(receipt["value"])
        self.assertEqual(receipt["revision"], VALID_REVISION)

    def test_sequential_interpretations_keep_their_own_inputs(self):
        first = self.request("interpret", VALID)
        self.assert_ran(first, "ok")
        self.assertEqual(first["value"], "42")
        self.assertEqual(first["revision"], VALID_REVISION)
        second = self.request("interpret", NEGATIVE)
        self.assert_ran(second, "ok")
        self.assertEqual(second["value"], "-7")
        self.assertNotEqual(second["revision"], first["revision"])

    def test_invalid_source_is_refused_without_diagnostic_text(self):
        receipt = self.request("check", INVALID)
        self.assert_ran(receipt, "refused")
        self.assertEqual(receipt["code"], "SPX-U101")

    def test_effect_without_permit_is_refused(self):
        receipt = self.request("check", UNPERMITTED_EFFECT)
        self.assert_ran(receipt, "refused")
        self.assertEqual(receipt["code"], "SPX-E101")

    def test_source_cannot_grant_itself_an_effect(self):
        receipt = self.request("interpret", DECLARED_EFFECT)
        self.assert_ran(receipt, "refused")

        self.assertEqual(receipt["code"], "EFFECT_GRANT_REFUSED")

    def test_implicit_output_permission_is_refused(self):
        module = VALID.replace(b"6 * 7", b'println("hello"); 0')
        receipt = self.request("check", module)
        self.assert_ran(receipt, "refused")
        self.assertEqual(receipt["code"], "EFFECT_GRANT_REFUSED")

    def test_source_drift_is_refused(self):
        receipt = self.request("interpret", VALID, source_sha256=sha256(NEGATIVE))
        self.assertEqual(receipt["status"], "refused", receipt)
        self.assertEqual(receipt["code"], "SOURCE_DRIFT")
        self.assertFalse(receipt["removed"])

    def test_compiler_digest_mismatch_is_refused(self):
        receipt = self.request("check", VALID, compiler_sha256="0" * 64)
        self.assertEqual(receipt["status"], "refused", receipt)
        self.assertEqual(receipt["code"], "COMPILER_DIGEST")
        self.assertFalse(receipt["removed"])

    def test_inadmissible_bytes_never_succeed(self):
        for name, source in (
            ("oversize", b" " * (MAX_SOURCE_BYTES + 1)),
            ("not UTF-8", b"module sample.\xff;\n"),
        ):
            with self.subTest(name):
                receipt = self.request("check", source)
                self.assertNotEqual(receipt["status"], "ok", receipt)
                self.assertFalse(receipt["code"].startswith("SPX-"), receipt)

    def test_timeout_tears_down(self):
        receipt = self.request("interpret", VALID, timeout=1)
        self.assertIs(receipt["removed"], True, receipt)
        if receipt["status"] == "ok":
            self.skipTest("VM finished within one second; timeout not exercised")
        self.assertEqual(receipt["status"], "error", receipt)
        self.assertEqual(receipt["code"], "TIMEOUT")

    def test_interruption_tears_down(self):
        digest = sha256(VALID)
        process = self.start("interpret", digest, COMPILER_SHA256, 30)
        try:
            process.stdin.write(VALID)
            process.stdin.close()
            process.stdin = None  # communicate() must not flush a closed pipe
            deadline = time.monotonic() + 20
            interrupted = False
            while process.poll() is None and time.monotonic() < deadline:
                root = next(self.scratch.iterdir(), None)
                if root is None:
                    time.sleep(0.01)
                    continue
                # Watch only the VM corresponding to this private request.
                name = root.name[:36]
                self.assertRegex(name, r"^spx-[0-9a-f]{32}$")
                probe = subprocess.run(
                    ["/opt/homebrew/bin/container", "inspect", name],
                    stdout=subprocess.PIPE,
                    stderr=subprocess.DEVNULL,
                    timeout=3,
                )
                if probe.returncode == 0 and json.loads(probe.stdout):
                    interrupted = True
                    break
                time.sleep(0.025)
            if interrupted:
                process.send_signal(signal.SIGINT)
        finally:
            stdout, stderr = self.finish(process, None, 30)
        self.assertTrue(interrupted, "runner exited before it was interrupted")
        receipt = self.receipt(
            process.returncode,
            stdout,
            stderr,
            "interpret",
            {digest},
            {COMPILER_SHA256},
        )
        self.assert_ran(receipt, "error")
        self.assertEqual(receipt["code"], "CANCELLED")
        gone = subprocess.run(
            ["/opt/homebrew/bin/container", "inspect", name],
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            timeout=3,
        )
        self.assertTrue(gone.returncode != 0 or json.loads(gone.stdout) == [])


if __name__ == "__main__":
    unittest.main()
