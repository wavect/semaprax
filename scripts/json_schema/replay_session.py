"""Expand a pair of independently pinned, complete prepared slot streams offline."""

import argparse
import hashlib
import io
import os
from pathlib import Path
import stat
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from admission import Refusal, expect  # noqa: E402
import diagnostics  # noqa: E402
import generate  # noqa: E402
import re2_compiler  # noqa: E402
import replay_slots  # noqa: E402
import validate_batch as batch  # noqa: E402


class Transcript:
    def __init__(self, stream, pin):
        self.stream = stream
        self.pin = pin
        self.digest = hashlib.sha256()

    def take(self, limit=batch.REQUEST_LIMIT + 1):
        raw = self.stream.readline(limit + 1)
        expect(raw.endswith(b"\n") and len(raw) <= limit, "transcript-line")
        self.digest.update(raw)
        return raw

    def finish(self):
        expect(not self.stream.read(1), "transcript-extra")
        expect("sha256:" + self.digest.hexdigest() == self.pin, "transcript-drift")


def expand(requests, replies, count, engine_pin, compiler=None):
    """Stage a complete live-format reply before making any bytes available."""
    expect(type(count) is int and 1 <= count <= 128, "frame-count")
    setup = requests.take()
    ready = replies.take()
    sources, lookup = replay_slots.prepare(
        setup, ready, requests.take(), engine_pin, compiler
    )
    staged = io.BytesIO()
    staged.write(generate.encode({"ready": [r["binding"] for r in lookup.values()]}))
    for _ in range(count):
        result = replay_slots.expand_frame(
            lookup, requests.take(), replies.take(diagnostics.LIMIT)
        )
        staged.write(batch.expanded_frame(result))
    requests.finish()
    replies.finish()
    replay_slots.check_inputs(sources, compiler)
    return staged.getvalue()


def open_input(path):
    expect(path.is_absolute(), "paths")
    # Keep a FIFO from blocking before fstat. Only regular files are admitted.
    fd = os.open(path, os.O_RDONLY | os.O_NONBLOCK | getattr(os, "O_NOFOLLOW", 0))
    try:
        expect(stat.S_ISREG(os.fstat(fd).st_mode), "paths")
        return os.fdopen(fd, "rb")
    except BaseException:
        os.close(fd)
        raise


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    re2_compiler.add_arguments(parser)
    parser.add_argument("--engine-pin", required=True)
    parser.add_argument("--frames", type=int, required=True)
    for name in ("requests", "replies"):
        parser.add_argument("--" + name, type=Path, required=True)
        parser.add_argument("--" + name + "-pin", required=True)
    args = parser.parse_args()
    try:
        with open_input(args.requests) as requests, open_input(args.replies) as replies:
            result = expand(
                Transcript(requests, args.requests_pin),
                Transcript(replies, args.replies_pin),
                args.frames,
                args.engine_pin,
                re2_compiler.from_arguments(args),
            )
    except Refusal as error:
        sys.stderr.buffer.write(
            generate.encode(dict(error=error.code, path=error.path))
        )
        return 2
    except (OSError, ValueError, TypeError, KeyError, RuntimeError):
        sys.stderr.buffer.write(generate.encode(dict(error="validation-unavailable")))
        return 2
    sys.stdout.buffer.write(result)
    return 0


if __name__ == "__main__":
    sys.exit(main())
