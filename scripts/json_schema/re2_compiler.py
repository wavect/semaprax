"""An explicit, pinned, bounded compiler for the optional Go pattern profile."""

import hashlib
import os
from pathlib import Path
import re
import selectors
import subprocess
import time

from admission import Refusal, expect
from native_session import _tool


def validate(data, path):
    """Require a complete canonical sequence of indexed, total DFA rows."""

    def word(at):
        return int.from_bytes(data[at : at + 2], "big")

    def require(ok):
        expect(ok, "re2-table", path)

    require(6 <= len(data) <= 65535 and word(0) == len(data) and word(2) == 2)
    states = word(4)
    at = 6 + states * 2
    require(1 <= states <= 4096 and at <= len(data))
    for state in range(states):
        require(word(6 + 2 * state) == at and at + 3 <= len(data))
        count = word(at)
        require(1 <= count <= 8192 and data[at + 2] <= 1)
        at += 3
        require(at + 5 * count <= len(data))
        last = -1
        for _ in range(count):
            upper = int.from_bytes(data[at : at + 3], "big")
            require(last < upper <= 0x10FFFF and word(at + 3) < states)
            last = upper
            at += 5
        require(last == 0x10FFFF)
    require(at == len(data))


def invoke(tool, raw, path):
    # The only input is one pattern (at most 256 bytes). Bound output while
    # reading so even a faulty producer cannot fill the host's address space.
    deadline = time.monotonic() + 10
    with subprocess.Popen(
        [tool],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        env={"GOMAXPROCS": "1", "GOMEMLIMIT": "64MiB", "LC_ALL": "C"},
        cwd=tool.parent,
        bufsize=0,
    ) as child:
        try:
            if raw:
                expect(child.stdin.write(raw) == len(raw), "re2-compiler", path)
            child.stdin.close()
            data = bytearray()
            with selectors.DefaultSelector() as selector:
                selector.register(child.stdout, selectors.EVENT_READ)
                while True:
                    remaining = deadline - time.monotonic()
                    expect(
                        remaining > 0 and selector.select(remaining),
                        "re2-timeout",
                        path,
                    )
                    chunk = os.read(child.stdout.fileno(), 65536 - len(data))
                    if not chunk:
                        break
                    data.extend(chunk)
                    expect(len(data) <= 65535, "re2-table", path)
            status = child.wait(timeout=max(0, deadline - time.monotonic()))
        except BaseException:
            child.kill()
            raise
    if status in (2, 3) and not data:
        raise Refusal("re2-syntax" if status == 2 else "re2-limit", path)
    expect(status == 0, "re2-compiler", path)
    validate(data, path)
    return bytes(data)


class Compiler:
    """One trusted executable and bounded cache per CLI invocation."""

    def __init__(self, tool, pin):
        expect(
            isinstance(tool, Path) and tool.is_absolute() and not tool.is_symlink(),
            "paths",
        )
        self.tool = tool
        self.key = _tool(tool)
        expect(type(pin) is str and re.fullmatch("sha256:[0-9a-f]{64}", pin), "re2-pin")
        with tool.open("rb") as stream:
            expect(
                "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest() == pin,
                "re2-pin",
            )
        self.pin = pin
        self.cache = {}
        self.check()

    def check(self):
        expect(_tool(self.tool) == self.key, "tool-drift")

    def __call__(self, text, path):
        raw = text.encode("utf-8")
        expect(len(raw) <= 256, "re2-limit", path)
        self.check()
        if raw not in self.cache:
            expect(len(self.cache) < 256, "pattern-count", path)
            try:
                table = invoke(self.tool, raw, path)
            except subprocess.TimeoutExpired:
                raise Refusal("re2-timeout", path) from None
            self.check()
            self.cache[raw] = table
        return self.cache[raw]


def add_arguments(parser):
    parser.add_argument("--re2-compiler", type=Path)
    parser.add_argument("--re2-pin")


def from_arguments(args):
    if args.re2_compiler is None and args.re2_pin is None:
        return None
    expect(args.re2_compiler is not None and args.re2_pin is not None, "re2-tools")
    return Compiler(args.re2_compiler, args.re2_pin)
