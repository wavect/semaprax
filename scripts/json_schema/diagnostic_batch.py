"""Amortize a v5 binding over a length-framed sequence of exact documents."""

import json
import re

from admission import Refusal, expect
import diagnostics as single
from table import digest, encode

WIRE = "spx.diagnostics.batch.1"
MIXED = "spx.diagnostics.mixed.1"


def documents_digest(documents):
    expect(type(documents) is list and 1 <= len(documents) <= 32, "batch-size")
    expect(all(type(d) is bytes and len(d) <= 4096 for d in documents), "document-size")
    return digest(
        WIRE.encode()
        + b"\0"
        + b"".join(len(d).to_bytes(4, "big") + d for d in documents)
    )


def batch(report, documents, results):
    pin = documents_digest(documents)
    expect(type(results) is list and len(results) == len(documents), "batch-size")
    entries = []
    for doc, words in zip(documents, results):
        packet = json.loads(single.packet(report, doc, words))
        entries.append(packet[3:])
    return encode([WIRE, report["binding"], pin, entries])


def expand_batch(raw, report, binding, documents):
    pin = documents_digest(documents)
    return _expand(
        raw, [WIRE, binding, pin], [(report, binding, doc) for doc in documents]
    )


def _request(inputs):
    """Bind the sequence of (report, separately pinned binding, raw document)."""
    expect(type(inputs) is list and 1 <= len(inputs) <= 64, "batch-size")
    frame = bytearray(MIXED.encode() + b"\0")
    for request in inputs:
        expect(type(request) is tuple and len(request) == 3, "request")
        report, pin, doc = request
        expect(type(pin) is str and re.fullmatch("sha256:[0-9a-f]{64}", pin), "digest")
        expect(type(report) is dict and report.get("binding") == pin, "stale")
        expect(type(doc) is bytes and len(doc) <= 4096, "document-size")
        frame.extend(pin.encode("ascii"))
        frame.extend(len(doc).to_bytes(4, "big"))
        frame.extend(doc)
    return [MIXED, digest(frame)]


def mixed_packet(inputs, results):
    header = _request(inputs)
    expect(type(results) is list and len(results) == len(inputs), "batch-size")
    entries = [
        json.loads(single.packet(report, doc, words))[3:]
        for (report, _, doc), words in zip(inputs, results)
    ]
    return encode([*header, entries])


def expand_mixed(raw, inputs):
    return _expand(raw, _request(inputs), inputs)


def _expand(raw, header, inputs):
    expect(type(raw) is bytes and 0 < len(raw) <= single.LIMIT, "batch-size")
    try:
        data = json.loads(raw.decode("ascii"))
        expect(
            type(data) is list
            and len(data) == len(header) + 1
            and data[0] == header[0],
            "batch",
        )
        expect(data[:-1] == header, "stale")
        expect(encode(data) == raw, "noncanonical")
        entries = data[-1]
        expect(type(entries) is list and len(entries) == len(inputs), "batch-size")
        output = bytearray()
        for record, (report, binding, doc) in zip(entries, inputs):
            expect(type(record) is list and len(record) == 2, "batch")
            packet = encode([single.WIRE, binding, digest(doc), *record])
            output.extend(single.expand(packet, report, binding, doc))
            expect(len(output) <= single.LIMIT, "output-limit")
        return bytes(output)
    except Refusal:
        raise
    except (ValueError, RecursionError, TypeError):
        raise Refusal("batch") from None
