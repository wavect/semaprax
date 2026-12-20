"""Private, synchronous Unix transport for one compiler session."""

from contextlib import contextmanager
import json
import os
from pathlib import Path
import selectors
import signal
import subprocess
import tempfile
from time import monotonic

import graph_batch
import regression
import review
from regression import require


REQUEST = 8 << 20
RESPONSE = 32 << 20
TIMEOUT = 60
MAX_REQUESTS = 4096


def _wait(poller, deadline):
    remaining = deadline - monotonic()
    require(remaining > 0 and poller.select(remaining), "worker deadline")


def _send(pipe, wire, deadline):
    pending = memoryview(wire)
    with selectors.DefaultSelector() as poller:
        poller.register(pipe, selectors.EVENT_WRITE)
        while pending:
            _wait(poller, deadline)
            try:
                written = os.write(pipe.fileno(), pending)
            except BlockingIOError:
                continue
            require(written > 0, "worker closed input")
            pending = pending[written:]


def _line(pipe, limit, deadline):
    raw = bytearray()
    with selectors.DefaultSelector() as poller:
        poller.register(pipe, selectors.EVENT_READ)
        while True:
            _wait(poller, deadline)
            try:
                part = os.read(pipe.fileno(), min(limit - len(raw) + 1, 65536))
            except BlockingIOError:
                continue
            require(part, "worker closed output")
            raw.extend(part)
            require(len(raw) <= limit, "worker response limit")
            if b"\n" in part:
                require(
                    raw.endswith(b"\n") and raw.count(b"\n") == 1 and b"\r" not in raw,
                    "worker framing",
                )
                return bytes(raw)


def _decode(raw, wire, seq):
    reply = json.loads(
        raw.decode("utf-8"),
        object_pairs_hook=graph_batch.unique,
        parse_constant=graph_batch.invalid_number,
    )
    require(
        type(reply) is dict
        and reply.keys() == {"seq", "request", "code", "data"}
        and type(reply["seq"]) is int
        and reply["seq"] == seq
        and reply["request"] == review.digest(wire)
        and type(reply["code"]) is int
        and reply["code"] in (0, 1)
        and type(reply["data"]) is str
        and reply["data"].endswith("\n"),
        "worker reply binding",
    )
    return reply["code"], reply["data"].encode()


class _Worker:
    def __init__(self, process, directory, compiler, binary, counters, original):
        self.process, self.directory = process, directory
        self.compiler, self.binary = compiler, binary
        self.seq = 0
        self.counters = counters
        counters.update(worker_graph=0, worker_interpret=0, worker_trace=0)
        self.stamp = original
        self.aborted = False
        # The deadline includes any concurrent inventory work by the parent.
        self.startup_deadline = monotonic() + TIMEOUT

    def check(self):
        if self.startup_deadline is not None:
            require(
                _line(self.process.stdout, 6, self.startup_deadline) == b"ready\n",
                "worker startup",
            )
            require(
                regression.file_digest(self.compiler) == self.binary,
                "worker startup drift",
            )
            self.startup_deadline = None
        require(
            self.process.poll() is None
            and graph_batch.stamp(self.compiler) == self.stamp,
            "worker stopped or changed",
        )
        with selectors.DefaultSelector() as poller:
            for pipe in (self.process.stdout, self.process.stderr):
                poller.register(pipe, selectors.EVENT_READ)
            require(not poller.select(0), "worker unsolicited output or EOF")

    def exchange(self, op, source, function="", args=()):
        self.check()
        require(
            self.seq < MAX_REQUESTS and len(source) <= review.MAX_SOURCE,
            "worker input limit",
        )
        self.seq += 1
        wire = review.encode(
            dict(
                seq=self.seq,
                op=op,
                source=source.decode("utf-8"),
                function=function,
                args=list(args),
            )
        )
        require(len(wire) <= REQUEST, "worker request limit")
        deadline = monotonic() + TIMEOUT
        _send(self.process.stdin, wire, deadline)
        raw = _line(self.process.stdout, RESPONSE, deadline)
        reply = _decode(raw, wire, self.seq)
        self.check()
        self.counters["worker_" + op] += 1
        return reply

    def graph(self, compiler, binary, source):
        require(
            compiler == self.compiler and binary == self.binary, "worker compiler drift"
        )
        code, data = self.exchange("graph", source)
        require(code == 0, "worker graph refused")
        return data

    def interpret(self, work, cmd):
        require(
            len(cmd) >= 5
            and list(cmd[:4]) == [self.compiler, "interpret", "probe.spx", "--function"]
            and type(cmd[4]) is str
            and cmd[4],
            "worker command",
        )
        tail = list(cmd[5:])
        trace = tail == ["--contract-trace"]
        require(
            trace
            or (
                len(tail) % 2 == 0
                and all(flag == "--arg" for flag in tail[::2])
                and all(type(value) is str for value in tail[1::2])
            ),
            "worker arguments",
        )
        source = review.read(work / "probe.spx", review.MAX_SOURCE)
        probe = self.directory / "probe.spx"
        with probe.open("xb") as stream:
            stream.write(source)
        result = self.exchange(
            "trace" if trace else "interpret", source, cmd[4], tail[1::2]
        )
        require(
            not probe.is_symlink() and review.read(probe, review.MAX_SOURCE) == source,
            "worker probe drift",
        )
        probe.unlink()
        return result

    def abort(self):
        self.aborted = True
        if self.process.poll() is None:
            try:
                os.killpg(self.process.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            self.process.wait(timeout=5)


@contextmanager
def start(compiler, binary, scratch, counters, *, defer_ready=False):
    require(os.name == "posix", "preview worker requires Unix")
    original = graph_batch.stamp(compiler)
    with tempfile.TemporaryDirectory(prefix="preview-worker-", dir=scratch) as root:
        with subprocess.Popen(
            [compiler, "--preview-worker"],
            cwd=root,
            env={"LC_ALL": "C"},
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            start_new_session=True,
            bufsize=0,
        ) as process:
            worker = _Worker(process, Path(root), compiler, binary, counters, original)
            try:
                for pipe in (process.stdin, process.stdout, process.stderr):
                    os.set_blocking(pipe.fileno(), False)
                if not defer_ready:
                    worker.check()
                yield worker
                if worker.aborted:
                    return
                worker.check()
                process.stdin.close()
                require(
                    process.wait(timeout=5) == 0
                    and not process.stdout.read(1)
                    and not process.stderr.read(1),
                    "worker shutdown",
                )
            finally:
                worker.abort()
