"""One invocation's immutable compiler bytes for repeated exact comparisons."""

from contextlib import contextmanager
import hashlib
import os

import review
from regression import require


# Large debug CLI builds exceed the preview session's 256 MiB budget.
# Keep at most one executable, and stream all other tools as before.
LIMIT = 320 << 20
BLOCK = 512 << 10


class CompilerReads:
    def __init__(self, path):
        self.path = path
        self.blocks = None

    def digest(self, path, stream):
        if path != self.path:
            return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()
        if self.blocks is None:
            size = os.fstat(stream.fileno()).st_size
            if not 0 < size <= LIMIT:
                return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()
            digest = hashlib.sha256()
            blocks = []
            for offset in range(0, size, BLOCK):
                requested = min(size - offset, BLOCK)
                chunk = stream.read(requested)
                require(len(chunk) == requested, "short compiler read")
                digest.update(chunk)
                blocks.append(chunk)
            require(not stream.read(1), "compiler grew during read")
            self.blocks = tuple(blocks)
            self.identity = "sha256:" + digest.hexdigest()
        else:
            # Size and timestamps cannot establish identity. Compare through
            # EOF, including a partial final block, on every subsequent read.
            for expected in self.blocks:
                require(stream.read(len(expected)) == expected, "compiler byte drift")
            require(not stream.read(1), "compiler length drift")
        return self.identity


@contextmanager
def checking(compiler):
    token = review._tool_reads.set(CompilerReads(compiler))
    try:
        yield
    finally:
        review._tool_reads.reset(token)
