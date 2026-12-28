"""Encode one independent attempt or a resident plan of successive versions."""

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


def session(base: bytes, candidates: list[bytes]) -> bytes:
    """Return one resident plan bound to the initial snapshot, including LF."""
    r.require(type(base) is bytes and len(base) <= r.MAX_SOURCE, "invalid base")
    r.require(type(candidates) is list and 1 <= len(candidates) <= 63, "invalid rounds")
    r.require(all(type(data) is bytes for data in candidates), "bytes required")
    r.require(len(base) + sum(map(len, candidates)) <= r.MAX_INPUT, "cumulative source limit")
    before = base
    plan = [r.digest(base)]
    wire_bytes = len(r.encode([base.decode()]))
    for candidate in candidates:
        packet = request(before, candidate)
        # Restoring the digest prefix and LF costs the same for either
        # candidate edit shape. Bound the full wire before retaining edits.
        wire_bytes += len(packet) + len(b"sha256:\n")
        r.require(wire_bytes <= r.MAX_INPUT, "frame budget")
        digest, edits = r.decode(packet)
        r.require("sha256:" + digest == r.digest(before), "stale round")
        plan.append(edits)
        before = candidate
    raw = r.encode(plan)
    sources, _ = r.prepare(base, raw)
    r.require(sources == [base, *candidates], "session replay mismatch")
    return raw


def _session_input(raw: bytes) -> list[bytes]:
    r.require(len(raw) <= r.MAX_INPUT, "input limit")
    versions = r.decode(raw)
    r.require(
        type(versions) is list and 1 <= len(versions) <= 63
        and all(type(text) is str for text in versions),
        "expected 1–63 successive strings",
    )
    return [text.encode() for text in versions]


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--base", required=True, type=Path)
    parser.add_argument("--session", action="store_true", help="read a JSON array of successive sources")
    args = parser.parse_args()
    try:
        base = r.read_base(args.base)
        if args.session:
            wire = session(base, _session_input(sys.stdin.buffer.read(r.MAX_INPUT + 1)))
        else:
            wire = request(base, sys.stdin.buffer.read(r.MAX_SOURCE + 1))
        r.require(r.read_base(args.base) == base, "base changed")
    except (OSError, ValueError, RecursionError) as exc:
        print(f"edit sender refused: {exc}", file=sys.stderr)
        return 2
    sys.stdout.buffer.write(wire)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
