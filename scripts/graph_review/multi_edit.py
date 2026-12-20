"""Bounded canonical multi-replacement encoding for aligned UTF-8 edits."""

import json
import edit_packet as single
import review
from regression import require

SCHEMA = "spx.edits.v1"
MAX_EDITS = 128


def pack(before, after):
    require(max(len(before), len(after)) <= review.MAX_SOURCE, "oversized source")
    a, b = before.decode("utf-8"), after.decode("utf-8")
    best = single.pack(before, after)
    if a == b:
        return best
    for changes in (_runs(a, b), _lines(a, b)):
        edits = []
        for edit in changes:
            edits.append(edit)
            if len(edits) > MAX_EDITS:
                break
        if 1 < len(edits) <= MAX_EDITS:
            packet = review.encode([SCHEMA, single.baseline_id(before), edits])
            if len(packet) < len(best):
                best = packet
    return best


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
        len(row) == 3 and row[0] == SCHEMA and row[1] == single.baseline_id(before),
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
        len(after) <= review.MAX_SOURCE and pack(before, after) == wire,
        "noncanonical edits",
    )
    return after
