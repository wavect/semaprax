"""Bounded canonical multi-replacement encoding for UTF-8 edits."""

from bisect import bisect_left
import json
import edit_packet as single
import review
from regression import require

SCHEMA = "spx.edits.v1"
ANCHORED = "spx.edits.v2"
MAX_EDITS = 128
MAX_LINES = 8192


def pack(before, after, *, anchored=False):
    require(max(len(before), len(after)) <= review.MAX_SOURCE, "oversized source")
    a, b = before.decode("utf-8"), after.decode("utf-8")
    best = single.pack(before, after)
    if a == b:
        return best
    options = [(SCHEMA, _runs(a, b)), (SCHEMA, _lines(a, b))]
    if anchored:
        options.append((ANCHORED, _anchored(a, b)))
    for schema, changes in options:
        edits = []
        for edit in changes:
            edits.append(edit)
            if len(edits) > MAX_EDITS:
                break
        if 1 < len(edits) <= MAX_EDITS:
            packet = review.encode([schema, single.baseline_id(before), edits])
            if len(packet) < len(best):
                best = packet
    return best


def _unique_lines(text):
    """Map unique LF-terminated lines to scalar positions, in source order."""
    seen = {}
    start = 0
    while (end := text.find("\n", start)) >= 0:
        line = text[start : end + 1]
        seen[line] = None if line in seen else start
        start = end + 1
    return seen


def _anchors(a, b):
    # Longest increasing subsequence of unique matches in the second file.
    # Keep the lowest ending position for each length and record predecessors.
    right = _unique_lines(b)
    ends, tails, nodes = [], [], []
    for line, i in _unique_lines(a).items():
        j = right.get(line)
        if i is None or j is None:
            continue
        k = bisect_left(ends, j)
        nodes.append((i, j, len(line), tails[k - 1] if k else None))
        if k == len(ends):
            ends.append(j)
            tails.append(len(nodes) - 1)
        else:
            ends[k], tails[k] = j, len(nodes) - 1
    path = []
    current = tails[-1] if tails else None
    while current is not None:
        i, j, width, current = nodes[current]
        path.append((i, j, width))
    yield from reversed(path)
    yield len(a), len(b), 0


def _anchored(a, b):
    if max(a.count("\n"), b.count("\n")) > MAX_LINES:
        return
    start = offset = 0
    for x, y, width in _anchors(a, b):
        stop, end = x, y
        while start < stop and offset < end and a[start] == b[offset]:
            start += 1
            offset += 1
        while start < stop and offset < end and a[stop - 1] == b[end - 1]:
            stop -= 1
            end -= 1
        if start != stop or offset != end:
            yield [start, stop, b[offset:end]]
        start, offset = x + width, y + width


def _runs(a, b):
    if len(a) != len(b):
        return
    i = 0
    while i < len(a):
        if a[i] == b[i]:
            i += 1
            continue
        start = i
        while i < len(a) and a[i] != b[i]:
            i += 1
        yield [start, i, b[start:i]]


def _lines(a, b):
    # Align on LF without materializing a list of up to a million lines.
    if a.count("\n") != b.count("\n"):
        return
    i = j = 0
    while i < len(a) or j < len(b):
        left = a.find("\n", i)
        right = b.find("\n", j)
        if left < 0:
            left, right = len(a), len(b)
        x, y = i, j
        while x < left and y < right and a[x] == b[y]:
            x += 1
            y += 1
        stop, end = left, right
        while stop > x and end > y and a[stop - 1] == b[end - 1]:
            stop -= 1
            end -= 1
        if x != stop or y != end:
            yield [x, stop, b[y:end]]
        i, j = left + 1, right + 1


def restore(before, wire):
    require(
        len(before) <= review.MAX_SOURCE and len(wire) <= single.LIMIT, "size limit"
    )
    row = json.loads(wire.decode("utf-8"))
    require(type(row) is list and row, "invalid packet")
    if row[0] == single.SCHEMA:
        return single.restore(before, wire)
    require(
        len(row) == 3
        and row[0] in (SCHEMA, ANCHORED)
        and row[1] == single.baseline_id(before),
        "wrong baseline or schema",
    )
    edits = row[2]
    require(type(edits) is list and 0 < len(edits) <= MAX_EDITS, "invalid edits")
    source = before.decode("utf-8")
    pieces, end = [], 0
    for edit in edits:
        require(type(edit) is list and len(edit) == 3, "invalid edit")
        start, stop, text = edit
        require(
            type(start) is int
            and type(stop) is int
            and type(text) is str
            and end <= start <= stop <= len(source)
            and (start < stop or text),
            "invalid range",
        )
        pieces.extend((source[end:start], text))
        end = stop
    pieces.append(source[end:])
    after = "".join(pieces).encode("utf-8")
    require(
        len(after) <= review.MAX_SOURCE
        and pack(before, after, anchored=row[0] == ANCHORED) == wire,
        "noncanonical edits",
    )
    return after
