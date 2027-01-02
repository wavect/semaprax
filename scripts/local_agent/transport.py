"""Bounded MCP stdio client for one trusted `serve-workspace-mcp` process.

The wall deadline and output budget are application checks made by this parent,
not OS confinement. Server text never reaches an exception message: errors carry
a fixed short reason or a compiler diagnostic code only.
"""

import json
import os
import re
import selectors
import signal
import subprocess
import time

PROTOCOL_VERSION = "2025-11-25"
MAX_REQUEST_BYTES = 128 * 1024
KILL_GRACE_SECONDS = 2.0
_CHUNK = 64 * 1024
_CODE = re.compile(r"SPX-[A-Z]{1,4}[0-9]{1,6}")


def _code(text, fallback):
    match = _CODE.search(text)
    return match.group() if match else fallback


class Session:
    """Single-use context manager; one deadline covers start through shutdown.

    A tool refusal raises ValueError and leaves the session usable. A transport
    failure kills the process group and closes the session. `settled` is true
    after exit only if the server was reaped and both output pipes reached EOF.
    """

    def __init__(self, compiler, manifest, policy, *, timeout_ms, max_output_bytes):
        for path in (compiler, manifest, policy):
            if not path.is_absolute():
                raise ValueError("absolute path required")
        for bound in (timeout_ms, max_output_bytes):
            if type(bound) is not int or bound <= 0:
                raise ValueError("invalid budget")
        self._argv = [str(compiler), "serve-workspace-mcp", str(manifest), str(policy)]
        self._cwd = str(manifest.parent)
        self._timeout = timeout_ms / 1000
        self._budget = max_output_bytes
        self._process = None
        self._selector = None
        self._started = False
        self._open = False
        self._killed = False
        self._next_id = 0
        self._stdout = bytearray()
        self._stderr = bytearray()
        self._outgoing = memoryview(b"")
        self.output_bytes = 0
        self.settled = False

    @property
    def started(self):
        return self._process is not None

    def __enter__(self):
        if self._started:
            raise ValueError("session already used")
        self._started = True
        self._deadline = time.monotonic() + self._timeout
        try:
            self._process = subprocess.Popen(
                self._argv,
                cwd=self._cwd,
                env={"LC_ALL": "C"},
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                bufsize=0,
                start_new_session=True,
            )
        except (OSError, ValueError):
            raise ValueError("server start failed") from None
        try:
            self._selector = selectors.PollSelector()
            for pipe, buffer in (
                (self._process.stdout, self._stdout),
                (self._process.stderr, self._stderr),
            ):
                os.set_blocking(pipe.fileno(), False)
                self._selector.register(pipe, selectors.EVENT_READ, buffer)
            os.set_blocking(self._process.stdin.fileno(), False)
            self._open = True
            result = self._request(
                "initialize",
                {
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": {},
                    "clientInfo": {"name": "semaprax-local-agent", "version": "1"},
                },
            )
            if result.get("protocolVersion") != PROTOCOL_VERSION:
                self._fail("protocol version")
            self._send({"jsonrpc": "2.0", "method": "notifications/initialized"})
        except BaseException:
            self._kill()
            raise
        return self

    def __exit__(self, kind, value, traceback):
        if not self._open:
            return False
        if kind is not None:
            self._kill()
            return False
        try:
            self._finish()
        except BaseException:
            self._kill()
            raise
        return False

    def call(self, method, params):
        """Call one slash-style method and return its inner JSON-RPC result."""
        try:
            result = self._request(
                "tools/call",
                {"name": method.replace("/", "__"), "arguments": params},
            )
            try:
                if (
                    len(result["content"]) != 1
                    or result["content"][0]["type"] != "text"
                ):
                    raise ValueError
                inner = json.loads(result["content"][0]["text"])
                if inner["jsonrpc"] != "2.0" or inner["id"] != 0:
                    raise ValueError
                refused = "error" in inner
                if result["isError"] is not refused:
                    raise ValueError
                if not refused and not isinstance(inner["result"], dict):
                    raise ValueError
            except (KeyError, IndexError, TypeError, ValueError, RecursionError):
                self._fail("protocol")
        except ValueError:
            raise
        except BaseException:
            # An interrupted exchange (cancellation) cannot be resumed safely.
            self._kill()
            raise
        if refused:
            raise ValueError(_code(json.dumps(inner["error"]), "request refused"))
        return inner["result"]

    def _request(self, method, params):
        self._next_id += 1
        request_id = self._next_id
        self._send(
            {"jsonrpc": "2.0", "id": request_id, "method": method, "params": params}
        )
        while (end := self._stdout.find(b"\n")) < 0:
            if not self._reading():
                self._fail(
                    _code(self._stderr.decode("utf-8", "replace"), "server exited")
                )
            self._pump()
        line = bytes(self._stdout[:end])
        del self._stdout[: end + 1]
        try:
            response = json.loads(line)
            if response["jsonrpc"] != "2.0" or response["id"] != request_id:
                raise ValueError
            error = response.get("error")
            if error is None and not isinstance(response["result"], dict):
                raise ValueError
        except (KeyError, TypeError, AttributeError, ValueError, RecursionError):
            self._fail("protocol")
        if error is not None:
            raise ValueError(_code(json.dumps(error), "request refused"))
        return response["result"]

    def _send(self, message):
        if not self._open:
            raise ValueError("session closed")
        try:
            frame = json.dumps(message, separators=(",", ":"), allow_nan=False).encode(
                "ascii"
            )
        except (TypeError, ValueError, RecursionError):
            raise ValueError("invalid request") from None
        if len(frame) > MAX_REQUEST_BYTES:
            raise ValueError("request limit")
        stdin = self._process.stdin
        if stdin.closed:
            return  # The reader reports why the server stopped accepting input.
        self._outgoing = memoryview(frame + b"\n")
        self._selector.register(stdin, selectors.EVENT_WRITE)
        while self._outgoing:
            self._pump()
        if not stdin.closed:
            self._selector.unregister(stdin)

    def _reading(self):
        return any(key.data is not None for key in self._selector.get_map().values())

    def _pump(self):
        """Move some bytes, draining output even while a write is blocked."""
        remaining = self._deadline - time.monotonic()
        if remaining <= 0:
            self._fail("timeout")
        for key, _ in self._selector.select(remaining):
            try:
                if key.data is None:
                    self._outgoing = self._outgoing[os.write(key.fd, self._outgoing) :]
                    continue
                # One byte past the budget is enough to detect exhaustion.
                chunk = os.read(
                    key.fd, min(_CHUNK, self._budget - self.output_bytes + 1)
                )
            except BlockingIOError:
                continue
            except OSError:
                chunk = b""
            if not chunk:
                self._selector.unregister(key.fileobj)
                key.fileobj.close()
                if key.data is None:
                    self._outgoing = memoryview(b"")
                continue
            self.output_bytes += len(chunk)
            if self.output_bytes > self._budget:
                self._fail("output limit")
            key.data.extend(chunk)

    def _finish(self):
        """Close stdin, then let the server authenticate its source and exit."""
        self._process.stdin.close()
        while self._reading():
            self._pump()
        try:
            status = self._process.wait(max(0, self._deadline - time.monotonic()))
        except subprocess.TimeoutExpired:
            self._fail("timeout")
        self._open = False
        self._selector.close()
        self.settled = True
        if status != 0:
            raise ValueError(
                _code(self._stderr.decode("utf-8", "replace"), "server exited")
            )
        if self._stdout:
            raise ValueError("protocol")

    def _fail(self, reason):
        self._kill()
        raise ValueError(reason) from None

    def _kill(self):
        """Kill the unreaped process group, reap it, and discard its output."""
        process = self._process
        if process is None or self.settled or self._killed:
            return
        self._killed = True
        self._open = False
        if process.returncode is None:
            try:
                os.killpg(process.pid, signal.SIGKILL)
            except (ProcessLookupError, PermissionError):
                process.kill()
        grace = time.monotonic() + KILL_GRACE_SECONDS
        try:
            process.wait(KILL_GRACE_SECONDS)
            reaped = True
        except subprocess.TimeoutExpired:
            reaped = False
        drained = True
        for pipe in (process.stdout, process.stderr):
            drained = self._discard(pipe, grace) and drained
        for pipe in (process.stdin, process.stdout, process.stderr):
            pipe.close()
        if self._selector is not None:
            self._selector.close()
        self.settled = reaped and drained

    @staticmethod
    def _discard(pipe, deadline):
        if pipe.closed:
            return True
        os.set_blocking(pipe.fileno(), False)
        while time.monotonic() < deadline:
            try:
                if not os.read(pipe.fileno(), _CHUNK):
                    return True
            except BlockingIOError:
                time.sleep(0.01)
            except OSError:
                return False
        return False
