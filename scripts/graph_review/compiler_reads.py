"""One private compiler snapshot per invocation, never an execution path."""

from contextlib import contextmanager, ExitStack
import hashlib
import os
import sys
import tempfile
import threading

import review
from regression import require


LIMIT = 320 << 20
BLOCK = 512 << 10
LIBRARY_LIMIT = 48 << 20


class CompilerReads:
    def __init__(self, path, scratch, resources):
        self.path = path
        self.scratch = scratch
        self.resources = resources
        self.blocks = []
        self.size = None
        self.backing = None
        self.staged = False
        self.reader = None
        self.failure = None
        self.library = None
        self.library_blocks = None

    def start(self):
        # Overlap a single sequential read with solver imports. Only this
        # thread builds the snapshot. All checks wait for it before use.
        require(
            self.path.is_absolute() and self.path.is_file(),
            "absolute executable required",
        )
        size = self.path.stat().st_size
        if not 0 < size <= LIMIT:
            return
        self.size = size
        if self.scratch is not None:
            # The worker owns this private, unlinked (on Unix) handle. No
            # path is reopened, mapped as code or handed to a child.
            staged = self.scratch / "compiler.snapshot"
            if sys.platform == "darwin" and staged.exists():
                require(
                    not staged.is_symlink() and staged.is_file(), "invalid snapshot"
                )
                self.backing = self.resources.enter_context(staged.open("rb"))
                staged.unlink()
                self.staged = True
            else:
                self.backing = self.resources.enter_context(
                    tempfile.TemporaryFile(dir=self.scratch)
                )
        reader = threading.Thread(target=self._snapshot, name="compiler-identity")
        reader.start()
        self.reader = reader

    def _snapshot(self):
        try:
            if self.staged:
                # Fewer handoffs to Python while the main thread imports Z3.
                # Hash only the bytes read, including the final partial block.
                digest = hashlib.sha256()
                buffer = memoryview(bytearray(min(self.size, 2 << 20)))
                remaining = self.size
                while remaining:
                    count = self.backing.readinto(buffer[:remaining])
                    require(count, "snapshot length drift")
                    digest.update(buffer[:count])
                    remaining -= count
                require(not self.backing.read(1), "snapshot length drift")
                self.identity = "sha256:" + digest.hexdigest()
                return
            digest = hashlib.sha256()
            with self.path.open("rb") as stream:
                for offset in range(0, self.size, BLOCK):
                    requested = min(self.size - offset, BLOCK)
                    chunk = stream.read(requested)
                    require(len(chunk) == requested, "short compiler read")
                    digest.update(chunk)
                    if self.backing is None:
                        self.blocks.append(chunk)
                    else:
                        require(
                            self.backing.write(chunk) == requested,
                            "short snapshot write",
                        )
                require(not stream.read(1), "compiler grew during read")
            if self.backing is not None:
                self.backing.flush()
            self.identity = "sha256:" + digest.hexdigest()
        except BaseException as error:
            self.failure = error

    def join(self):
        if self.reader is not None:
            self.reader.join()
            self.reader = None
        if self.failure is not None:
            raise self.failure

    def expected(self):
        if self.backing is None:
            yield from self.blocks
            return
        self.backing.seek(0)
        for offset in range(0, self.size, BLOCK):
            requested = min(self.size - offset, BLOCK)
            chunk = self.backing.read(requested)
            require(len(chunk) == requested, "short snapshot read")
            yield chunk
        require(not self.backing.read(1), "snapshot length drift")

    def select_library(self, path):
        # Called by the inventory thread only, after validating Z3's actual
        # loaded library. Other tools and non-batch callers keep streaming.
        require(self.library in (None, path), "solver library path drift")
        self.library = path

    def library_digest(self, stream):
        if self.library_blocks is None:
            size = os.fstat(stream.fileno()).st_size
            if not 0 < size <= LIBRARY_LIMIT:
                return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()
            digest = hashlib.sha256()
            blocks = []
            for offset in range(0, size, BLOCK):
                requested = min(size - offset, BLOCK)
                chunk = stream.read(requested)
                require(len(chunk) == requested, "short solver library read")
                digest.update(chunk)
                blocks.append(chunk)
            require(not stream.read(1), "solver library length drift")
            self.library_identity = "sha256:" + digest.hexdigest()
            self.library_blocks = tuple(blocks)
            return self.library_identity
        for block in self.library_blocks:
            require(stream.read(len(block)) == block, "solver library byte drift")
        require(not stream.read(1), "solver library length drift")
        return self.library_identity

    def digest(self, path, stream):
        if path == self.library and path != self.path:
            return self.library_digest(stream)
        if path != self.path or self.size is None:
            return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()
        # Even the first live identity check must inspect the newly opened
        # file. The background read never authorizes compiler execution.
        self.join()
        for expected in self.expected():
            require(stream.read(len(expected)) == expected, "compiler byte drift")
        require(not stream.read(1), "compiler length drift")
        return self.identity


@contextmanager
def checking(compiler, *, scratch=None, batch=False):
    with ExitStack() as resources:
        reads = CompilerReads(compiler, scratch, resources)
        reads.batch = batch
        reads.start()
        resources.callback(reads.join)
        token = review._tool_reads.set(reads)
        try:
            yield
        finally:
            review._tool_reads.reset(token)
