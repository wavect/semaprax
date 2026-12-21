"""Reversibly group canonical sparse responses for one generation binding."""

import argparse
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import responses as r  # noqa: E402
from admission import Refusal, expect  # noqa: E402
from table import encode, unpack  # noqa: E402

WIRE = "spx.groups.1"
MAX_CODES = 256


def join(packets, binding, report=None):
    """Deduplicate by code, preserving every batch boundary, result and row."""
    expect(type(packets) in (list, tuple) and 1 <= len(packets) <= MAX_CODES, "groups")
    groups = []
    entries = {}
    total = size = 0
    for raw in packets:
        expect(type(raw) is bytes, "packet")
        size += len(raw)
        expect(size <= r.LIMIT, "batch-bytes")
        r.expand(raw, binding)
        _, _, codes, items = json.loads(raw)
        total += len(codes)
        expect(total <= MAX_CODES, "batch-size")
        groups.append(codes)
        for code, item in zip(r.observed(codes), items, strict=True):
            expect(entries.setdefault(code, item) == item, "conflict")
    rows = [entries[i] for i in sorted(entries)]
    raw = encode([WIRE, binding, groups, rows])
    expect(len(raw) <= r.LIMIT, "group-size")
    if report is not None:
        verify_rows(groups, rows, binding, report)
    return raw


def verify_rows(groups, rows, binding, report):
    # The union has the same ordered entries as one flat sparse batch.
    # This checks the complete table only once, regardless of group count.
    codes = [i for group in groups for i in group]
    flat = encode([r.WIRE, binding, codes, rows])
    r.expand(flat, binding, report)
    return dict(zip(r.observed(codes), rows, strict=True))


def split(raw, binding, report=None):
    """Recover canonical sparse lines, optionally checking their table mapping."""
    expect(type(raw) is bytes and 0 < len(raw) <= r.LIMIT, "group-size")
    try:
        packet = json.loads(raw.decode("ascii"))
        expect(
            type(packet) is list and len(packet) == 4 and packet[0] == WIRE, "packet"
        )
        _, claimed, groups, rows = packet
        expect(claimed == binding, "stale")
        expect(type(groups) is list and 1 <= len(groups) <= MAX_CODES, "groups")
        total = 0
        for codes in groups:
            r.observed(codes)
            total += len(codes)
            expect(total <= MAX_CODES, "batch-size")
        expect(encode(packet) == raw, "noncanonical")
    except Refusal:
        raise
    except (ValueError, RecursionError):
        raise Refusal("packet") from None
    entries = verify_rows(groups, rows, binding, report)
    packets = []
    size = 0
    for codes in groups:
        items = [entries[i] for i in r.observed(codes)]
        line = encode([r.WIRE, binding, codes, items])
        size += len(line)
        expect(size <= r.LIMIT, "batch-bytes")
        packets.append(line)
    return packets


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("mode", choices=("join", "split"))
    parser.add_argument("binding")
    parser.add_argument(
        "--verify",
        action="store_true",
        help="append the packed table as a final stdin line",
    )
    args = parser.parse_args()
    try:
        limit = r.LIMIT * (2 if args.verify else 1)
        data = sys.stdin.buffer.read(limit + 1)
        expect(0 < len(data) <= limit, "batch-bytes")
        expect(data.count(b"\n") <= MAX_CODES + int(args.verify), "groups")
        expect(data.endswith(b"\n") and b"\r" not in data, "noncanonical")
        lines = data.splitlines(keepends=True)
        report = unpack(lines.pop(), args.binding) if args.verify else None
        if args.mode == "join":
            output = join(lines, args.binding, report)
        else:
            expect(len(lines) == 1, "groups")
            output = b"".join(split(lines[0], args.binding, report))
    except Refusal as error:
        sys.stderr.buffer.write(encode(dict(error=error.code, path=error.path)))
        return 1
    sys.stdout.buffer.write(output)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
