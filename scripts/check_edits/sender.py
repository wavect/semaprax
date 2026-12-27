"""Encode one independent attempt from an exact candidate on stdin."""

import argparse
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import attempt  # noqa: E402
import resident as r  # noqa: E402


def _span(before, after, offset):
    # Compare Unicode scalars, then convert the two retained-base positions
    # to UTF-8 bytes. The suffix cannot overlap the already matched prefix.
    shared = min(len(before), len(after))
    start = 0
    while start < shared and before[start] == after[start]:
        start += 1
    end, stop = len(before), len(after)
    while end > start and stop > start and before[end - 1] == after[stop - 1]:
        end -= 1
        stop -= 1
    return [
        offset + len(before[:start].encode()),
        offset + len(before[:end].encode()),
        after[start:stop],
    ]


def _lines(text):
    # Only LF separates corresponding lines. CR and other separators are
    # literal text. Yield the final line even when it is empty.
    start = 0
    while (end := text.find("\n", start)) != -1:
        yield text[start:end]
        start = end + 1
    yield text[start:]


def _sparse(before, after):
    if before.count("\n") != after.count("\n"):
        return None
    edits = []
    offset = 0
    for old, new in zip(_lines(before), _lines(after), strict=True):
        if old != new:
            if len(edits) == 128:
                return None
            edits.append(_span(old, new, offset))
        offset += len(old.encode()) + 1
    return edits


def request(base: bytes, candidate: bytes) -> bytes:
    """Return canonical attempt bytes, or raise ValueError before publication."""
    r.require(type(base) is bytes and type(candidate) is bytes, "bytes required")
    r.require(len(base) <= r.MAX_SOURCE and len(candidate) <= r.MAX_SOURCE, "source limit")
    before, after = base.decode(), candidate.decode()
    r.require(before != after, "no change")
    digest = r.digest(base).removeprefix("sha256:")
    wire = r.encode([digest, [_span(before, after, 0)]])[:-1]
    edits = _sparse(before, after)
    if edits:
        sparse = r.encode([digest, edits])[:-1]
        if len(sparse) < len(wire):
            wire = sparse
    # Both constructions are ordered, disjoint and boundary-aligned. The
    # resident digest prefix adds seven bytes to either wire. A longer wire
    # cannot rescue a frame overflow or a refused base frame.
    r.require(attempt.restore(base, wire) == candidate, "candidate replay mismatch")
    return wire


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--base", required=True, type=Path)
    args = parser.parse_args()
    try:
        base = r.read_base(args.base)
        wire = request(base, sys.stdin.buffer.read(r.MAX_SOURCE + 1))
        r.require(r.read_base(args.base) == base, "base changed")
    except (OSError, ValueError) as exc:
        print(f"edit sender refused: {exc}", file=sys.stderr)
        return 2
    sys.stdout.buffer.write(wire)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
