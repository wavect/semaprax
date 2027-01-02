"""Black-box tests for the operator-controlled MCP stdio transport.

They need Apple silicon, a running Apple container service, the pinned image
already installed, and two environment variables.

  SEMAPRAX_GUEST_COMPILER  absolute path of the pinned Linux aarch64 compiler
  TMPDIR                   existing directory for private state directories

Missing provisioning fails the tests. The whole file launches at most four VMs,
one at a time. Each client is a separate server process with its own credential.
"""

import hashlib
import json
import os
import secrets
import select
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

SERVER = Path(__file__).resolve().with_name("mcp.py")
CONTAINER = "/opt/homebrew/bin/container"
COMPILER_SHA256 = "c24f9f39038707d135a8d51ad8327ba696d71b5098b030a4d5a3d8945b6bc96b"
PROTOCOL = "2025-11-25"
VM_SECONDS = 30
# One request may use its wall budget and then the separate teardown budget.
CALL_SECONDS = VM_SECONDS + 30
REPLY_SECONDS = 15
MAX_OUTPUT_BYTES = 1 << 20
TOOLS = {"check": "semaprax_check", "interpret": "semaprax_run"}
RECEIPT_FIELDS = {
    "schema",
    "operation",
    "source_sha256",
    "compiler_sha256",
    "image",
    "removed",
    "status",
    "code",
    "value",
    "revision",
    "principal",
}

# Appears in every source and must never be echoed.
CANARY = "canary_7f3a91"


def module(name, expression):
    return (
        f"module sample.{name};\n"
        f'@id("app.main") fn main() -> i64 {{ let {CANARY} = {expression}; {CANARY} }}\n'
    )


CALC = module("calc", "6 * 7")
NEGATIVE = module("negative", "3 - 10")


def sha256(text):
    return hashlib.sha256(text.encode()).hexdigest()


def unique_object(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("duplicate member")
    return result


def grant(principal, token, operation, source, **changes):
    return {
        "id": secrets.token_hex(16),
        "principal": principal,
        "token_sha256": sha256(token),
        "source_sha256": sha256(source),
        "compiler_sha256": COMPILER_SHA256,
        "operation": operation,
        "expires": int(time.time()) + 3600,
        "uses": 1,
        **changes,
    }


def call_params(operation, source, **changes):
    arguments = {
        "source": source,
        "source_sha256": sha256(source),
        "compiler_sha256": COMPILER_SHA256,
        **changes,
    }
    return {"name": TOOLS[operation], "arguments": arguments}


class Session:
    """One MCP client and the server process that its launcher started."""

    def __init__(self, compiler, state, errors, token):
        environment = dict(os.environ)
        environment.pop("SEMAPRAX_MCP_TOKEN", None)
        if token is not None:
            environment["SEMAPRAX_MCP_TOKEN"] = token
        self.errors = errors
        self.output = bytearray()
        self.consumed = 0
        self.last_id = 0
        self.cancelled = set()
        with errors.open("xb") as stderr:
            self.process = subprocess.Popen(
                [
                    sys.executable,
                    "-I",
                    "-B",
                    str(SERVER),
                    "--compiler",
                    compiler,
                    "--state",
                    str(state),
                    "--timeout",
                    str(VM_SECONDS),
                ],
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=stderr,
                env=environment,
                bufsize=0,
            )

    def fill(self, deadline):
        """Read more output. Return False at end of file."""
        remaining = deadline - time.monotonic()
        stream = self.process.stdout
        if remaining <= 0 or not select.select([stream], [], [], remaining)[0]:
            raise AssertionError("server did not answer in time")
        chunk = os.read(stream.fileno(), 65_536)
        self.output += chunk
        if len(self.output) > MAX_OUTPUT_BYTES:
            raise AssertionError("server output exceeds its bound")
        return bool(chunk)

    def receive(self, seconds):
        deadline = time.monotonic() + seconds
        while (end := self.output.find(b"\n", self.consumed)) < 0:
            if not self.fill(deadline):
                raise AssertionError("server closed its output early")
        line = bytes(self.output[self.consumed : end])
        self.consumed = end + 1
        message = json.loads(line, object_pairs_hook=unique_object)
        if message.get("jsonrpc") != "2.0":
            raise AssertionError("reply is not JSON-RPC 2.0")
        return message

    def send(self, method, params=None, request_id=None):
        message = {"jsonrpc": "2.0", "method": method}
        if params is not None:
            message["params"] = params
        if request_id is not None:
            message["id"] = request_id
        self.process.stdin.write(json.dumps(message).encode() + b"\n")

    def start(self, method, params=None):
        self.last_id += 1
        self.send(method, params, self.last_id)
        return self.last_id

    def request(self, method, params=None, seconds=REPLY_SECONDS):
        """The next message must answer this request, so stray replies fail."""
        request_id = self.start(method, params)
        reply = self.receive(seconds)
        if reply.get("id") != request_id:
            raise AssertionError("server answered a different request")
        return reply

    def cancel(self, request_id):
        self.cancelled.add(request_id)
        params = {"requestId": request_id, "reason": "test"}
        self.send("notifications/cancelled", params)

    def disconnect(self):
        """Close standard input, collect the last output and await the exit."""
        self.process.stdin.close()
        deadline = time.monotonic() + CALL_SECONDS
        while self.fill(deadline):
            pass
        return self.process.wait(max(0.1, deadline - time.monotonic()))

    def stop(self):
        """Last resort. Ask for cleanup first, since a kill can leak a VM."""
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(CALL_SECONDS)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait()
        self.process.stdin.close()
        self.process.stdout.close()


class McpTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        compiler = os.environ.get("SEMAPRAX_GUEST_COMPILER", "")
        parent = os.environ.get("TMPDIR", "")
        if not os.path.isabs(compiler) or not os.path.isabs(parent):
            raise RuntimeError("set absolute SEMAPRAX_GUEST_COMPILER and TMPDIR")
        with open(compiler, "rb") as handle:
            actual = hashlib.file_digest(handle, "sha256").hexdigest()
        if actual != COMPILER_SHA256:
            raise RuntimeError("SEMAPRAX_GUEST_COMPILER is not the pinned release")
        cls.compiler = compiler
        cls.parent = os.path.realpath(parent)

    def setUp(self):
        temporary = tempfile.TemporaryDirectory(
            prefix="spx-mcp-test-", dir=self.parent, ignore_cleanup_errors=True
        )
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.state = self.root / "state"
        self.state.mkdir(mode=0o700)
        self.alice = secrets.token_hex(32)
        self.bob = secrets.token_hex(32)
        self.sessions = []

    def tearDown(self):
        running = []
        for session in self.sessions:
            if session.process.poll() is None:
                running.append(session)
                try:
                    session.disconnect()
                except (AssertionError, OSError, ValueError, subprocess.TimeoutExpired):
                    pass
        stuck = [s for s in running if s.process.poll() is None]
        for session in self.sessions:
            session.stop()
        self.assertEqual(stuck, [], "server ignored the end of its input")
        private = [CANARY, self.alice, self.bob, str(self.state), self.compiler]
        for session in self.sessions:
            errors = session.errors.read_bytes()
            self.assertLessEqual(len(errors), 4_096)
            for text in private:
                # Name no value here, because one of them is a credential.
                leaked = text.encode() in session.output + errors
                self.assertFalse(leaked, "private text reached an output stream")
            for line in session.output.splitlines():
                self.assertNotIn(json.loads(line).get("id"), session.cancelled)
        self.assertEqual(self.scratch(), [], "scratch not cleaned")
        for path in self.state.iterdir():
            content = path.read_bytes()
            for text in (CANARY, self.alice, self.bob):
                self.assertFalse(text.encode() in content, f"{path.name} leaks")

    def scratch(self):
        return list(self.state.glob("spx-*-*"))

    def write_policy(self, *grants):
        # The new file is complete before it replaces the old one.
        staged = self.root / "grants.new"
        with os.fdopen(
            os.open(staged, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "w"
        ) as handle:
            json.dump({"grants": grants}, handle)
        os.replace(staged, self.state / "grants.json")

    def connect(self, token):
        errors = self.root / f"stderr-{len(self.sessions)}"
        session = Session(self.compiler, self.state, errors, token)
        self.sessions.append(session)
        reply = session.request(
            "initialize",
            {
                "protocolVersion": PROTOCOL,
                "capabilities": {},
                "clientInfo": {"name": "semaprax-test", "version": "1"},
            },
        )
        self.assertEqual(reply["result"]["protocolVersion"], PROTOCOL)
        self.assertIn("tools", reply["result"]["capabilities"])
        session.send("notifications/initialized")
        return session

    def tool_result(self, reply):
        self.assertNotIn("error", reply)
        result = reply["result"]
        self.assertEqual(set(result), {"content", "structuredContent", "isError"})
        (content,) = result["content"]
        self.assertEqual(set(content), {"type", "text"})
        self.assertEqual(content["type"], "text")
        self.assertEqual(json.loads(content["text"]), result["structuredContent"])
        return result

    def call(self, session, operation, source, **changes):
        params = call_params(operation, source, **changes)
        return self.tool_result(session.request("tools/call", params, CALL_SECONDS))

    def assert_refused(self, result, code):
        self.assertIs(result["isError"], True)
        self.assertEqual(
            result["structuredContent"], {"status": "refused", "code": code}
        )

    def assert_ran(self, result, principal, operation, source, value):
        receipt = result["structuredContent"]
        self.assertIs(result["isError"], False, receipt)
        self.assertEqual(set(receipt), RECEIPT_FIELDS)
        expected = {
            "schema": "semaprax.isolated.v1",
            "principal": principal,
            "operation": operation,
            "source_sha256": sha256(source),
            "compiler_sha256": COMPILER_SHA256,
            "removed": True,
            "status": "ok",
            "code": None,
            "value": value,
        }
        self.assertEqual({key: receipt[key] for key in expected}, expected)
        self.assertRegex(receipt["revision"], r"\Asha256:[0-9a-f]{64}\Z")
        self.assertEqual(self.scratch(), [])

    def wait_for_vm_directory(self, session):
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline:
            if found := self.scratch():
                self.assertEqual(len(found), 1, "more than one active invocation")
                name = found[0].name[:36]
                self.assertRegex(name, r"\Aspx-[0-9a-f]{32}\Z")
                probe = subprocess.run(
                    [CONTAINER, "inspect", name],
                    stdout=subprocess.PIPE,
                    stderr=subprocess.DEVNULL,
                    timeout=3,
                )
                if probe.returncode == 0 and json.loads(probe.stdout):
                    return name
            self.assertIsNone(session.process.poll(), "server exited early")
            time.sleep(0.01)
        self.fail("no scratch directory appeared")

    def assert_reclaimed(self, name):
        deadline = time.monotonic() + CALL_SECONDS
        while self.scratch():
            self.assertLess(time.monotonic(), deadline, "scratch not reclaimed")
            time.sleep(0.05)
        listing = subprocess.run(
            [CONTAINER, "list", "--all", "--quiet"],
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            timeout=10,
            check=True,
        )
        self.assertNotIn(name.encode(), listing.stdout.splitlines())

    def call_when_idle(self, session, operation, source):
        """Retry while a cancelled invocation still holds the shared slot."""
        for _ in range(40):
            result = self.call(session, operation, source)
            if result["structuredContent"].get("code") != "BUSY":
                return result
            time.sleep(0.5)
        self.fail("the slot was never released")

    def test_two_clients_spend_only_their_own_finite_grants(self):
        check = grant("alice", self.alice, "check", CALC)
        interpret = grant("bob", self.bob, "interpret", NEGATIVE)
        self.write_policy(check, interpret)
        alice = self.connect(self.alice)
        bob = self.connect(self.bob)
        listed = alice.request("tools/list")["result"]["tools"]
        self.assertEqual(
            sorted(tool["name"] for tool in listed), sorted(TOOLS.values())
        )

        # None of these may spend the single use that each client holds.
        for session, operation, source in (
            (alice, "interpret", NEGATIVE),
            (bob, "check", CALC),
        ):
            result = self.call(session, operation, source)
            self.assert_refused(result, "DENIED")
        stale = self.call(alice, "check", NEGATIVE, source_sha256=sha256(CALC))
        self.assert_refused(stale, "DENIED")
        extra = call_params("check", CALC, path="/")
        reply = alice.request("tools/call", extra)
        self.assertTrue("error" in reply or reply["result"]["isError"])

        result = self.call(alice, "check", CALC)
        self.assert_ran(result, "alice", "check", CALC, None)
        result = self.call(bob, "interpret", NEGATIVE)
        self.assert_ran(result, "bob", "interpret", NEGATIVE, "-7")

        self.assert_refused(self.call(alice, "check", CALC), "EXHAUSTED")
        self.assertEqual(alice.disconnect(), 0)
        restarted = self.connect(self.alice)
        self.assert_refused(self.call(restarted, "check", CALC), "EXHAUSTED")
        # An edited record with the same identity keeps its spend.
        self.write_policy({**check, "expires": check["expires"] + 60}, interpret)
        self.assert_refused(self.call(restarted, "check", CALC), "DENIED")
        self.write_policy(check, interpret)
        self.assert_refused(self.call(restarted, "check", CALC), "EXHAUSTED")

    def test_unapproved_requests_are_denied(self):
        approved = grant("alice", self.alice, "check", CALC)
        other = grant("bob", self.bob, "interpret", NEGATIVE)
        self.write_policy(approved, other)
        session = self.connect(self.alice)
        # The policy is read again on each admission, so one session suffices.
        for name, record, changes in (
            ("revoked", None, {}),
            ("expired", {**approved, "expires": int(time.time()) - 1}, {}),
            ("other operation", {**approved, "operation": "interpret"}, {}),
            ("other source", {**approved, "source_sha256": "0" * 64}, {}),
            ("other compiler", {**approved, "compiler_sha256": "0" * 64}, {}),
            ("stale compiler digest", approved, {"compiler_sha256": "0" * 64}),
            ("stale source digest", approved, {"source_sha256": "0" * 64}),
        ):
            with self.subTest(name):
                self.write_policy(other, *([record] if record else []))
                result = self.call(session, "check", CALC, **changes)
                self.assert_refused(result, "DENIED")

        self.write_policy(approved, other)
        for name, token in (
            ("missing", None),
            ("malformed", "not-a-token"),
            ("unknown", secrets.token_hex(32)),
        ):
            with self.subTest(credential=name):
                # The server still starts. Only the two tools are gated.
                stranger = self.connect(token)
                result = self.call(stranger, "check", CALC)
                self.assert_refused(result, "DENIED")
                self.assertEqual(stranger.disconnect(), 0)

    def test_cancellation_and_disconnect_reclaim_the_vm(self):
        self.write_policy(
            grant("alice", self.alice, "check", CALC),
            grant("bob", self.bob, "interpret", NEGATIVE),
        )
        alice = self.connect(self.alice)
        bob = self.connect(self.bob)

        pending = alice.start("tools/call", call_params("check", CALC))
        name = self.wait_for_vm_directory(alice)
        self.assert_refused(self.call(bob, "interpret", NEGATIVE), "BUSY")
        alice.cancel(pending)
        # The next reply must be for the ping and not for the cancelled call.
        self.assertEqual(alice.request("ping", seconds=CALL_SECONDS)["result"], {})
        self.assert_reclaimed(name)
        # A cancelled invocation was admitted, so it stays charged.
        result = self.call_when_idle(alice, "check", CALC)
        self.assert_refused(result, "EXHAUSTED")
        self.assertEqual(alice.disconnect(), 0)

        # The BUSY refusal left this single use intact.
        bob.start("tools/call", call_params("interpret", NEGATIVE))
        name = self.wait_for_vm_directory(bob)
        self.assertEqual(bob.disconnect(), 0)
        self.assert_reclaimed(name)
        restarted = self.connect(self.bob)
        result = self.call(restarted, "interpret", NEGATIVE)
        self.assert_refused(result, "EXHAUSTED")


if __name__ == "__main__":
    unittest.main()
