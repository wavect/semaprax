"""Private bounded sequential worker for standalone contract receipts."""

from pathlib import Path
import re
import select
import sys
import tempfile

ROOT = Path(__file__).resolve().parent
if "bundle_loader" not in sys.modules:
    sys.path.insert(0, str(ROOT))
import compiler_reads  # noqa: E402
import compiler_verify  # noqa: E402
import review  # noqa: E402

REQUEST = re.compile(rb"sha256:[0-9a-f]{64}\n\Z")
FRAME_SIZE = len(b"sha256:") + 64 + 1
MAX_REQUESTS = 32


def waiting(stream):
    """Only a complete valid request may supply the initial pin."""
    try:
        if not select.select([stream], [], [], 0)[0]:
            return False
        # A readable pipe may hold only a prefix. A buffered peek preserves
        # those bytes for readline and never waits for the remaining frame.
        return bool(REQUEST.fullmatch(stream.peek(FRAME_SIZE)[:FRAME_SIZE]))
    except (AttributeError, OSError, ValueError):
        # Windows cannot select on a pipe. Take the separate initial pin.
        return False


def main():
    if len(sys.argv) != 3:
        raise ValueError("expected compiler and source")
    compiler, source = map(Path, sys.argv[1:])
    if not compiler.is_absolute() or not source.is_absolute():
        raise ValueError("expected absolute paths")
    tempfile.tempdir = str(ROOT)
    with compiler_reads.checking(compiler, scratch=ROOT):
        # A complete waiting request makes the first proof's own checks the pin. They
        # start right away, so a separate inventory would repeat every read.
        # Otherwise pin the tools now and recheck them after the idle wait.
        initial_tools = initial_compiler = None
        if not waiting(sys.stdin.buffer):
            initial_tools, initial_compiler = compiler_verify.checked_identities(
                compiler
            )
        count = 0
        while True:
            request = sys.stdin.buffer.readline(FRAME_SIZE + 1)
            if not request:
                return
            if count >= MAX_REQUESTS or not REQUEST.fullmatch(request):
                raise ValueError("invalid request")
            count += 1
            expected = request[:-1].decode("ascii")
            data = review.read(source, review.MAX_SOURCE)
            if review.digest(data) != expected:
                raise ValueError("source drift")
            # _verify checks every tool before and after each proof.
            # CompilerReads compares every compiler byte with the first
            # read, including at the end of the invocation.
            code, wire = compiler_verify._verify(
                compiler, source, "full", None, None, None, pinned_tools=initial_tools
            )
            receipt = review.decode(wire, review.MAX_REPORT)
            if initial_tools is None:
                # _verify compared both with live reads after the proof.
                initial_tools = receipt["tools"]
                initial_compiler = receipt["compiler"]
            if (
                code not in (0, 3, 4)
                or review.encode(receipt) != wire
                or receipt.get("schema") != "semaprax.contract-verification.v1"
                or receipt.get("source") != expected
                or receipt.get("compiler") != initial_compiler
                or receipt.get("tools") != initial_tools
                or review.read(source, review.MAX_SOURCE) != data
            ):
                raise ValueError("receipt or input drift")
            sys.stdout.buffer.write(wire)
            sys.stdout.buffer.flush()


if __name__ == "__main__":
    try:
        main()
    except Exception:
        sys.exit(2)
