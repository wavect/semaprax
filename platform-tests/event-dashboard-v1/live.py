#!/usr/bin/env python3
"""Drive live.mjs through a real POSIX pseudo-terminal.

    python3 -IB live.py <generated npm dir>

Each case is a new Node process whose stdin is a PTY. This script types the
keys, sends the cancellation signal, and checks from outside that the terminal
mode was restored, the process exited by itself and its child is gone. It uses
only the Python standard library, loopback TCP and the Node found on PATH.
One JSON report goes to stdout.
"""

import json
import os
from pathlib import Path
import selectors
import shutil
import signal
import subprocess
import sys
import tempfile
import termios
import time

HOST = Path(__file__).resolve().with_name("live.mjs")
SCHEMA = "semaprax.event-dashboard-live-test.v1"
ENV = {"LC_ALL": "C"}
CASE_TIMEOUT_S = 30
EXIT_TIMEOUT_S = 3
IDLE_S = 0.5
CASES = ("quit", "peer_eof", "budget", "cancel", "deadline", "handler", "denied")


class Failure(Exception):
    pass


def require(condition, message):
    if not condition:
        raise Failure(message)


def terminal_mode(fd):
    mode = termios.tcgetattr(fd)
    # The kernel may set PENDIN itself when canonical mode returns.
    mode[3] &= ~getattr(termios, "PENDIN", 0)
    return mode


class Session:
    """One dashboard process and the JSON lines that it has printed."""

    def __init__(self, process):
        self.process = process
        self.deadline = time.monotonic() + CASE_TIMEOUT_S
        self.buffer = b""
        self.events = []
        self.selector = selectors.DefaultSelector()
        self.selector.register(process.stdout, selectors.EVENT_READ)

    def line(self):
        while b"\n" not in self.buffer:
            left = self.deadline - time.monotonic()
            require(left > 0 and self.selector.select(left), "timed out waiting for the dashboard")
            data = os.read(self.process.stdout.fileno(), 65_536)
            require(data, "the dashboard ended without a report")
            self.buffer += data
        line, self.buffer = self.buffer.split(b"\n", 1)
        value = json.loads(line)
        if "event" in value:
            self.events.append((value["event"]["tag"], value["event"]["byte"]))
        return value

    def until(self, condition, label):
        while not condition():
            value = self.line()
            require("report" not in value, f"stopped before {label}: {value}")

    def count(self, tag):
        return sum(1 for event in self.events if event[0] == tag)


def act(name, session, master, slave):
    """Wait for live progress, then type or cancel."""
    value = session.line()
    require(value.get("ready") is True, f"not ready: {value}")
    if name in ("quit", "peer_eof"):
        # These cases cannot end before the key below, so the mode is stable.
        flags = termios.tcgetattr(slave)[3]
        require(not flags & (termios.ICANON | termios.ECHO), "the terminal is not in raw mode")
    if name == "quit":
        session.until(
            lambda: session.count("child") >= 5 and ("socket", ord("s")) in session.events,
            "child and socket progress",
        )
        os.write(master, b"x")
        session.until(lambda: ("terminal", ord("x")) in session.events, "an ordinary key")
        children = session.count("child")
        session.until(lambda: session.count("child") > children, "more child output")
        os.write(master, b"q")
    elif name == "peer_eof":
        session.until(
            lambda: {("child", None), ("socket", None)} <= set(session.events), "both EOF events"
        )
        os.write(master, b"q")
    elif name == "cancel":
        time.sleep(IDLE_S)
        require(session.process.poll() is None, "the idle dashboard stopped early")
        session.process.send_signal(signal.SIGTERM)


def require_gone(pid):
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return
    raise Failure("the child process is still present")


def run_case(node, package, name):
    master, slave = os.openpty()
    process = session = None
    with tempfile.TemporaryFile() as errors:
        try:
            before = terminal_mode(slave)
            process = subprocess.Popen(
                [node, str(HOST), str(package), name, "--terminal"],
                stdin=slave, stdout=subprocess.PIPE, stderr=errors,
                env=ENV, start_new_session=True,
            )
            session = Session(process)
            act(name, session, master, slave)
            value = session.line()
            while "report" not in value:
                value = session.line()
            report = value["report"]
            require(report.get("status") == "passed", f"{report}")
            try:
                code = process.wait(EXIT_TIMEOUT_S)
            except subprocess.TimeoutExpired:
                raise Failure("the dashboard kept a resource open after its report") from None
            require(code == 0, f"exit {code}")
            rest = session.buffer + process.stdout.read()
            require(rest == b"", "output followed the report")
            require(report["events"] == len(session.events), "the reported event count differs")
            require(terminal_mode(slave) == before, "the terminal mode was not restored")
            require_gone(report["childPid"])
            return {key: report[key] for key in (
                "case", "reason", "events", "byTag", "score", "elapsedMs", "childExit",
            )}
        except (Failure, OSError, ValueError, KeyError, TypeError) as error:
            errors.seek(0)
            detail = errors.read()[-1000:].decode("utf-8", "replace")
            raise Failure(f"{name}: {error} {detail}".rstrip()) from error
        finally:
            if process is not None:
                if process.poll() is None:
                    # The child shares this new session's process group.
                    try:
                        os.killpg(process.pid, signal.SIGKILL)
                    except (ProcessLookupError, PermissionError):
                        if process.poll() is None:
                            process.kill()
                    process.wait()
                process.stdout.close()
            if session is not None:
                session.selector.close()
            os.close(master)
            os.close(slave)


def require_refused(node, package, *arguments, code, text):
    result = subprocess.run(
        [node, str(HOST), str(package), *arguments],
        stdin=subprocess.DEVNULL, capture_output=True, env=ENV,
        timeout=CASE_TIMEOUT_S, check=False,
    )
    output = (result.stdout + result.stderr).decode("utf-8", "replace")
    require(result.returncode == code and text in output, f"not refused: {output[-1000:]}")


def main():
    if len(sys.argv) != 2:
        print("usage: python3 -IB live.py <generated npm dir>", file=sys.stderr)
        return 2
    report = {"schema": SCHEMA, "status": "failed", "cases": []}
    try:
        package = Path(sys.argv[1]).resolve()
        require((package / "semaprax.bindings.js").is_file(), "not a generated npm package")
        node = shutil.which("node")
        require(node is not None, "node is not on PATH")
        node = os.path.abspath(node)
        require_refused(node, package, "quit", code=2, text="usage:")
        require_refused(
            node, package, "quit", "--terminal", code=1, text="stdin is not a terminal"
        )
        for name in CASES:
            report["cases"].append(run_case(node, package, name))
        report["status"] = "passed"
    except (Failure, OSError, subprocess.SubprocessError) as error:
        report["error"] = f"{type(error).__name__}: {error}"
    print(json.dumps(report, separators=(",", ":")))
    return 0 if report["status"] == "passed" else 1


if __name__ == "__main__":
    sys.exit(main())
