"""Bounded framed transport to the fixed native schema runtime."""

import os
from pathlib import Path
import selectors
import subprocess
import time

MAX_INPUT = 2 + 65535 + 6 + 32 * (4 + 4096)
MAX_OUTPUT = 6 + 32 * (1 + 65 * 8)
MAX_EXCHANGES = 1032


class Channel:
    def __init__(self, engine: Path, work: Path):
        self.engine, self.work = Path(engine), Path(work)
        if (
            not self.engine.is_absolute()
            or not self.engine.is_file()
            or not self.work.is_absolute()
            or not self.work.is_dir()
        ):
            raise ValueError("absolute engine and work paths required")
        self.process = None
        self.count = 0

    def __enter__(self):
        if self.process is not None:
            raise RuntimeError("channel already started")
        self.process = subprocess.Popen(
            [str(self.engine), "--stream"],
            cwd=self.work,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            env={
                "HOME": str(self.work),
                "TMPDIR": str(self.work),
                "LC_ALL": "C",
                "PATH": "/usr/bin:/bin",
            },
            bufsize=0,
        )
        try:
            os.set_blocking(self.process.stdin.fileno(), False)
            os.set_blocking(self.process.stdout.fileno(), False)
        except BaseException:
            self.close(kill=True)
            raise
        return self

    def exchange(self, payload: bytes) -> bytes:
        if self.process is None or self.process.poll() is not None:
            raise RuntimeError("channel is not running")
        if (
            type(payload) is not bytes
            or not 8 <= len(payload) <= MAX_INPUT
            or self.count >= MAX_EXCHANGES
        ):
            raise ValueError("invalid frame")
        self.count += 1
        request = len(payload).to_bytes(4, "big") + payload
        sent = 0
        response = bytearray()
        size = None
        deadline = time.monotonic() + 60
        try:
            with selectors.DefaultSelector() as selector:
                selector.register(self.process.stdin, selectors.EVENT_WRITE)
                selector.register(self.process.stdout, selectors.EVENT_READ)
                while size is None or len(response) < size + 4:
                    remaining = deadline - time.monotonic()
                    if remaining <= 0:
                        raise TimeoutError("runtime exchange timed out")
                    events = selector.select(remaining)
                    if not events:
                        raise TimeoutError("runtime exchange timed out")
                    for key, _ in events:
                        if key.fileobj is self.process.stdin:
                            try:
                                sent += os.write(key.fd, request[sent:])
                            except BlockingIOError:
                                continue
                            if sent == len(request):
                                selector.unregister(self.process.stdin)
                        else:
                            want = (4 if size is None else size + 4) - len(response)
                            try:
                                chunk = os.read(key.fd, want)
                            except BlockingIOError:
                                continue
                            if not chunk:
                                raise RuntimeError("runtime closed the channel")
                            response.extend(chunk)
                            if size is None and len(response) == 4:
                                size = int.from_bytes(response, "big")
                                if not 6 <= size <= MAX_OUTPUT:
                                    raise ValueError("invalid response frame")
                if sent != len(request):
                    raise RuntimeError("response before complete request")
            return bytes(response[4:])
        except BaseException:
            self.close(kill=True)
            raise

    def close(self, kill=False):
        proc, self.process = self.process, None
        if proc is None:
            return
        if proc.stdin:
            proc.stdin.close()
        if kill and proc.poll() is None:
            proc.kill()
        try:
            status = proc.wait(timeout=5)
            if not kill and proc.stdout.read(1):
                raise RuntimeError("unexpected trailing runtime output")
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
            if not kill:
                raise RuntimeError("runtime did not exit")
        finally:
            if proc.stdout:
                proc.stdout.close()
        if not kill and status != 0:
            raise RuntimeError("runtime exited with error")

    def __exit__(self, exc_type, exc, tb):
        self.close(kill=exc_type is not None)
