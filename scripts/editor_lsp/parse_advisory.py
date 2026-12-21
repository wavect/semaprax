"""Bounded, source-bound transport for the opt-in parse-only helper."""

import hashlib
import os
import re
import selectors
import stat
import subprocess
import time

from positions import Index
from wire import decode, require


class Helper:
    def __init__(self, path):
        require(type(path) is str and os.path.isabs(path))
        self.path = path
        self.identity = self._identity()

    def _identity(self):
        fd = os.open(
            self.path, os.O_RDONLY | os.O_NONBLOCK | getattr(os, "O_NOFOLLOW", 0)
        )
        try:
            before = os.fstat(fd)
            require(stat.S_ISREG(before.st_mode) and before.st_size <= 128 << 20)
            digest = hashlib.sha256()
            total = 0
            while True:
                chunk = os.read(fd, 65536)
                if not chunk:
                    break
                total += len(chunk)
                require(total <= 128 << 20)
                digest.update(chunk)
            after = os.fstat(fd)

            def identity(st):
                return (
                    st.st_dev,
                    st.st_ino,
                    st.st_size,
                    st.st_mtime_ns,
                    st.st_ctime_ns,
                )

            require(identity(before) == identity(after))
            return identity(before), digest.digest()
        finally:
            os.close(fd)

    def check(self):
        require(self._identity() == self.identity, "helper identity changed")


def _exchange(helper, scratch, source):
    helper.check()
    proc = subprocess.Popen(
        [helper.path],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        cwd=scratch,
        bufsize=0,
        env={"PATH": os.defpath, "HOME": scratch, "TMPDIR": scratch, "LC_ALL": "C"},
    )
    try:
        output = bytearray()
        sent = 0
        deadline = time.monotonic() + 30
        with selectors.DefaultSelector() as selector:
            for stream in (proc.stdin, proc.stdout, proc.stderr):
                os.set_blocking(stream.fileno(), False)
            if source:
                selector.register(proc.stdin, selectors.EVENT_WRITE, "input")
            else:
                proc.stdin.close()
            selector.register(proc.stdout, selectors.EVENT_READ, "output")
            selector.register(proc.stderr, selectors.EVENT_READ, "error")
            while selector.get_map():
                remaining = deadline - time.monotonic()
                require(remaining > 0, "helper timeout")
                events = selector.select(remaining)
                require(events, "helper timeout")
                for key, _ in events:
                    if key.data == "input":
                        count = os.write(key.fd, source[sent : sent + 65536])
                        require(count > 0)
                        sent += count
                        if sent == len(source):
                            selector.unregister(key.fileobj)
                            key.fileobj.close()
                    else:
                        chunk = os.read(key.fd, 65536)
                        if not chunk:
                            selector.unregister(key.fileobj)
                            key.fileobj.close()
                        elif key.data == "error":
                            raise ValueError("helper stderr")
                        else:
                            require(
                                len(output) + len(chunk) <= 1 << 20,
                                "helper output limit",
                            )
                            output.extend(chunk)
        remaining = deadline - time.monotonic()
        require(remaining > 0 and proc.wait(timeout=remaining) == 0)
        helper.check()
        return bytes(output)
    finally:
        if proc.poll() is None:
            proc.kill()
        proc.wait()
        for stream in (proc.stdin, proc.stdout, proc.stderr):
            if stream is not None:
                stream.close()


def analyze(helper, scratch, source):
    require(isinstance(helper, Helper))
    require(type(source) is bytes and len(source) <= 256 << 10)
    result = decode(_exchange(helper, scratch, source))
    require(
        type(result) is dict and set(result) == {"schema", "source", "status", "spans"}
    )
    require(
        result["schema"] == "semaprax.editor-parse-advisory.v1"
        and type(result["source"]) is str
        and result["source"].encode() == source
        and result["status"] in ("parsed", "parse_error", "limit")
    )
    spans = result["spans"]
    require(type(spans) is list and len(spans) <= 256)
    require(result["status"] == "parsed" or not spans)
    require(result["status"] != "limit", "advisory limit")
    index = Index(source)
    rows = []
    previous_end = 0
    for span in spans:
        require(
            type(span) is list and len(span) == 2 and all(type(x) is int for x in span)
        )
        start, end = span
        require(previous_end <= start < end <= len(source))
        position = index.range(start, end)["start"]
        literal = source[start:end]
        require(re.fullmatch(rb"(?:[0-9]+|true|false)", literal))
        require(
            start == 0
            or not (source[start - 1 : start].isalnum() or source[start - 1] == 95)
        )
        require(
            end == len(source)
            or not (source[end : end + 1].isalnum() or source[end] == 95)
        )
        rows.append(
            dict(
                severity="warning",
                code="SPX-EDITOR-PARSE001",
                message="parse-only advisory: discarded scalar literal",
                path=None,
                location=dict(
                    start=start,
                    end=end,
                    line=position["line"] + 1,
                    column=position["character"] + 1,
                ),
                help=None,
            )
        )
        previous_end = end
    return rows
