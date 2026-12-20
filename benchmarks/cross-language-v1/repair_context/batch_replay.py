"""Read-only consumer for semaprax.fmt-batch.v1 over an ordered in-memory snapshot."""

import hashlib
from common import CheckedFailure, strict_json

SCHEMA = "semaprax.fmt-batch.v1"


def require(condition, reason):
    if not condition:
        raise CheckedFailure("batch_replay", reason)


def inventory(manifest, sources):
    """The caller supplies files in exactly the order declared in the manifest."""
    h = hashlib.sha256(SCHEMA.encode() + b"\0")
    h.update(len(manifest).to_bytes(8, "big"))
    h.update(manifest)
    h.update(len(sources).to_bytes(8, "big"))
    for source in sources:
        h.update(len(source).to_bytes(8, "big"))
        h.update(source)
    return "sha256:" + h.hexdigest()


def replay(manifest, sources, raw):
    """Return all reconstructed bytes or raise. Never select files by path or write."""
    try:
        return _replay(manifest, sources, raw)
    except (ValueError, TypeError, KeyError, RecursionError) as error:
        raise CheckedFailure("batch_replay", "invalid wire encoding or UTF-8 boundary") from error


def _replay(manifest, sources, raw):
    require(len(raw) <= 65536, "wire size")
    response = strict_json(raw, "batch")
    require(
        type(response) is dict
        and set(response) == {"schema", "source_sha256", "canonical_sha256", "checked", "changes"},
        "incomplete batch",
    )
    require(
        response["schema"] == SCHEMA
        and type(response["checked"]) is int
        and response["checked"] == len(sources),
        "schema or count",
    )
    require(inventory(manifest, sources) == response["source_sha256"], "stale source")
    result = list(sources)
    changes = response["changes"]
    require(type(changes) is list and len(changes) <= len(result), "invalid changes")
    last = -1
    slots = 64
    remaining = 4096
    for change in changes:
        require(type(change) is list and len(change) == 2, "invalid change")
        index, edits = change
        require(type(index) is int and last < index < len(result), "out-of-order file")
        last = index
        require(type(edits) is list and 0 < len(edits) <= slots, "edit budget")
        slots -= len(edits)
        source = sources[index]
        cursor = 0
        out = bytearray()
        for edit in edits:
            require(type(edit) is list and len(edit) == 3, "invalid edit")
            start, end, text = edit
            require(
                type(start) is int
                and type(end) is int
                and cursor <= start <= end <= len(source)
                and type(text) is str,
                "invalid range",
            )
            payload = text.encode()
            remaining -= len(payload)
            require(remaining >= 0, "insertion budget")
            source[cursor:start].decode()
            source[start:end].decode()
            out.extend(source[cursor:start])
            out.extend(payload)
            cursor = end
        source[cursor:].decode()
        out.extend(source[cursor:])
        require(out != source, "unchanged row")
        result[index] = bytes(out)
    require(inventory(manifest, result) == response["canonical_sha256"], "canonical digest")
    return result
