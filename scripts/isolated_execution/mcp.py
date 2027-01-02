"""Local MCP stdio adapter for the per-request VM runner."""

from contextlib import ExitStack
import hashlib
import json
import os
from pathlib import Path
import re
import select
import signal
import subprocess
import sys
import time

# -I omits the script directory. Only import from this operator-owned checkout.
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import grants
import quarantine
import run

VERSION = "2025-11-25"
MAX_LINE = 512 * 1024
MAX_MESSAGES = 128
OPERATIONS = {"semaprax_check": "check", "semaprax_run": "interpret"}
PROPERTIES = {
    "source": {"type": "string", "minLength": 1, "maxLength": run.MAX_SOURCE},
    "source_sha256": {"type": "string", "pattern": "^" + run.HEX + "$"},
    "compiler_sha256": {"type": "string", "const": run.COMPILER},
}
TOOLS = [
    dict(
        name=name,
        description=description,
        inputSchema={
            "type": "object",
            "properties": PROPERTIES,
            "required": list(PROPERTIES),
            "additionalProperties": False,
        },
    )
    for name, description in (
        ("semaprax_check", "Check one approved UTF-8 module in a disposable Linux VM."),
        (
            "semaprax_run",
            "Interpret app.main from one approved module and return an i64.",
        ),
    )
]


def send(request_id, **body):
    raw = (
        json.dumps(
            dict(jsonrpc="2.0", id=request_id, **body),
            separators=(",", ":"),
            allow_nan=False,
        ).encode()
        + b"\n"
    )
    # Never let a stalled client prevent cancellation and cleanup.
    if len(raw) > 4096 or os.write(1, raw) != len(raw):
        raise BrokenPipeError()


def invalid(request_id, code=-32602):
    messages = {
        -32700: "Parse error",
        -32600: "Invalid Request",
        -32601: "Method not found",
        -32602: "Invalid params",
    }
    send(request_id, error=dict(code=code, message=messages[code]))


def respond(request_id, result):
    send(
        request_id,
        result={
            "content": [{"type": "text", "text": json.dumps(result, sort_keys=True)}],
            "structuredContent": result,
            "isError": result["status"] != "ok",
        },
    )


def denied(request_id, code="DENIED"):
    respond(request_id, dict(status="refused", code=code))


def valid_id(value):
    return (type(value) is int and abs(value) < 2**53) or (
        isinstance(value, str) and re.fullmatch(r"[a-zA-Z0-9._:-]{1,64}", value)
    )


def arguments(params):
    if set(params) != {"name", "arguments"} or not isinstance(params["name"], str):
        raise ValueError()
    operation = OPERATIONS.get(params["name"])
    values = params["arguments"]
    if (
        not operation
        or not isinstance(values, dict)
        or set(values) != set(PROPERTIES)
        or not all(isinstance(item, str) for item in values.values())
    ):
        raise ValueError()
    source = values["source"].encode("utf-8")
    digest = hashlib.sha256(source).hexdigest()
    if (
        not 0 < len(source) <= run.MAX_SOURCE
        or values["source_sha256"] != digest
        or values["compiler_sha256"] != run.COMPILER
    ):
        raise grants.Denied("DENIED")
    return operation, source, digest


class Job:
    """Hold the admission lock until the runner has completed its own teardown."""

    def __init__(self, request_id, args, token, operation, source, digest):
        self.request_id = request_id
        self.operation = operation
        self.digest = digest
        self.output = bytearray()
        self.pending = memoryview(source)
        self.cancelled = False
        self.deadline = time.monotonic() + args.timeout + 17
        with ExitStack() as stack:
            self.principal = stack.enter_context(
                grants.admit(args.state, token, operation, digest, run.COMPILER)
            )
            # Released after drain and before the slot.
            self.guard = stack.enter_context(quarantine.guard(args.state))
            self.child = subprocess.Popen(
                [
                    sys.executable,
                    "-I",
                    "-B",
                    str(HERE / "run.py"),
                    "--operation",
                    operation,
                    "--source-sha256",
                    digest,
                    "--compiler-sha256",
                    run.COMPILER,
                    "--compiler",
                    args.compiler,
                    "--scratch",
                    str(args.state),
                    "--timeout",
                    str(args.timeout),
                ],
                env={"PATH": "/usr/bin:/bin:/opt/homebrew/bin"},
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL,
                bufsize=0,
                start_new_session=True,
                # The lock outlives this server for as long as the runner does.
                pass_fds=(self.guard.descriptor,),
            )
            self.guard.launched()
            stack.callback(self.drain)
            os.set_blocking(self.child.stdin.fileno(), False)
            os.set_blocking(self.child.stdout.fileno(), False)
            self.stack = stack.pop_all()

    def cancel(self):
        if not self.cancelled:
            self.cancelled = True
            self.child.terminate()

    def drain(self):
        if self.child.poll() is None:
            self.cancel()
            try:
                self.child.wait(timeout=17)
            except subprocess.TimeoutExpired:
                self.child.kill()
                self.child.wait()
        # A shutdown can arrive before step() has read the final receipt.
        while len(self.output) <= 4096:
            chunk = self.child.stdout.read(4097 - len(self.output))
            if not chunk:
                break
            self.output.extend(chunk)
        self.child.stdin.close()
        self.child.stdout.close()
        self.guard.finish(self.output, self.child.returncode)

    def step(self):
        proc = self.child
        if time.monotonic() > self.deadline:
            raise TimeoutError()
        if not proc.stdin.closed:
            try:
                written = proc.stdin.write(self.pending)
                if written:
                    self.pending = self.pending[written:]
                if not self.pending:
                    proc.stdin.close()
            except BrokenPipeError:
                proc.stdin.close()
        chunk = proc.stdout.read(4097 - len(self.output))
        if chunk:
            self.output.extend(chunk)
            if len(self.output) > 4096:
                raise ValueError()
        if chunk != b"" or proc.poll() is None:
            return False
        if not self.cancelled:
            respond(self.request_id, self.receipt())
        return True

    def receipt(self):
        try:
            result = run.decode(self.output)
            if not isinstance(result, dict):
                raise ValueError()
            expected = dict(
                schema="semaprax.isolated.v1",
                image=run.PIN,
                compiler_sha256=run.COMPILER,
                source_sha256=self.digest,
                operation=self.operation,
            )
            if any(result.pop(key) != value for key, value in expected.items()):
                raise ValueError()
            if result.pop("removed") is not True:
                raise ValueError()
            guest = run.validate(json.dumps(result).encode(), self.operation)
            if (
                self.child.returncode
                != {"ok": 0, "refused": 1, "error": 2}[guest["status"]]
            ):
                raise ValueError()
            return dict(expected, **guest, removed=True, principal=self.principal)
        except (ValueError, KeyError, TypeError, RecursionError, run.Fault):
            return dict(status="error", code="EXECUTION_FAILED")


class Session:
    def __init__(self, args, token):
        self.args = args
        self.token = token
        self.phase = "new"
        self.ids = set()
        self.stopping = False
        self.job = None

    def stop(self, *_):
        self.stopping = True

    def message(self, line):
        try:
            msg = run.decode(line)
        except (ValueError, RecursionError, run.Fault):
            return invalid(None, -32700)
        if (
            not isinstance(msg, dict)
            or msg.get("jsonrpc") != "2.0"
            or not isinstance(msg.get("method"), str)
            or msg.keys() - {"jsonrpc", "method", "id", "params"}
        ):
            return invalid(None, -32600)
        method = msg["method"]
        params = msg.get("params", {})
        if "id" not in msg:
            if not isinstance(params, dict):
                return
            if method == "notifications/initialized" and self.phase == "initializing":
                self.phase = "ready"
            elif (
                method == "notifications/cancelled"
                and self.job
                and valid_id(params.get("requestId"))
                and params["requestId"] == self.job.request_id
            ):
                self.job.cancel()
            return
        key = msg["id"]
        if not valid_id(key) or key in self.ids:
            return invalid(None, -32600)
        self.ids.add(key)
        if not isinstance(params, dict):
            return invalid(key)
        if method == "ping":
            return send(key, result={})
        if method == "initialize" and self.phase == "new":
            if (
                not isinstance(params.get("protocolVersion"), str)
                or not isinstance(params.get("clientInfo"), dict)
                or not isinstance(params.get("capabilities"), dict)
            ):
                return invalid(key)
            self.phase = "initializing"
            return send(
                key,
                result=dict(
                    protocolVersion=VERSION,
                    capabilities={"tools": {"listChanged": False}},
                    serverInfo={"name": "semaprax-isolated", "version": "1"},
                ),
            )
        if self.phase != "ready":
            return invalid(key, -32600)
        if method == "tools/list":
            return send(key, result={"tools": TOOLS}) if not params else invalid(key)
        if method != "tools/call":
            return invalid(key, -32601)
        try:
            parsed = arguments(params)
            if self.job:
                return denied(key, "BUSY")
            self.job = Job(key, self.args, self.token, *parsed)
        except grants.Denied as exc:
            code = str(exc)
            known = {"BUSY", "EXHAUSTED", "QUARANTINED"}
            return denied(key, code if code in known else "DENIED")
        except ValueError:
            return invalid(key)
        except OSError:
            return respond(key, dict(status="error", code="EXECUTION_FAILED"))

    def serve(self):
        for sig in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
            signal.signal(sig, self.stop)
        os.set_blocking(1, False)
        incoming = bytearray()
        messages = 0
        try:
            while not self.stopping:
                if self.job and self.job.step():
                    self.job.stack.close()
                    self.job = None
                if not select.select([0], [], [], 0.02 if self.job else 0.2)[0]:
                    continue
                chunk = os.read(0, 16384)
                if not chunk:
                    break
                incoming.extend(chunk)
                while b"\n" in incoming and not self.stopping:
                    line, _, incoming = incoming.partition(b"\n")
                    messages += 1
                    if len(line) > MAX_LINE or messages > MAX_MESSAGES:
                        return
                    self.message(line)
                if len(incoming) > MAX_LINE:
                    return
        finally:
            if self.job:
                self.job.stack.close()


def main():
    parser = run.Options(allow_abbrev=False)
    parser.add_argument("--compiler", required=True)
    parser.add_argument("--state", required=True)
    parser.add_argument("--timeout", type=int, default=15)
    try:
        args = parser.parse_args()
        if not 1 <= args.timeout <= 30 or not Path(args.compiler).is_absolute():
            return 2
        args.state = run.private(args.state)
        Session(args, os.environ.pop("SEMAPRAX_MCP_TOKEN", "")).serve()
    except Exception:
        # Never expose credentials, input lines, paths or child diagnostics.
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
