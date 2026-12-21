"""Bounded LSP partial project references from one authenticated snapshot."""

from wire import MAX_BODY, frame, require

MAX_REFERENCES = 32768
CHUNK = 64


def token(params):
    value = params["partialResultToken"]
    require(
        (type(value) is int and -(1 << 31) <= value < (1 << 31))
        or (type(value) is str and len(value.encode()) <= 256)
    )
    return value


def packets(snapshot, docs, encoding, uri, params, ident):
    progress = token(params)
    require(snapshot.status == "verified" and snapshot.agrees(docs), "stale project")
    site = snapshot.select(uri, encoding, params.get("position"))
    locations = snapshot.references(
        site, encoding, params, limit=MAX_REFERENCES, strict=True
    )
    return preflight(locations, progress, ident)


def preflight(rows, progress, ident):
    """Keep each location or complete call group together in one frame."""
    output = [
        dict(
            jsonrpc="2.0",
            method="$/progress",
            params=dict(token=progress, value=rows[i : i + CHUNK]),
        )
        for i in range(0, len(rows), CHUNK)
    ]
    output.append(dict(jsonrpc="2.0", id=ident, result=[]))
    # Validate all frames and the combined budget before any can be emitted.
    remaining = MAX_BODY
    for packet in output:
        remaining -= len(frame(packet))
        require(remaining >= 0, "project progress response limit")
    return output
