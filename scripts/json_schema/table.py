"""Lossless error-table transfer. The caller pins a binding from generation."""

import hashlib
import json
import re

from admission import Refusal, expect

STANDARD = [["ok", ""], ["document", ""], ["limit", ""]]


def encode(value):
    return (
        json.dumps(
            value,
            ensure_ascii=True,
            allow_nan=False,
            separators=(",", ":"),
            sort_keys=True,
        ).encode()
        + b"\n"
    )


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


WIRES = {"semaprax.schema.v1": "spx.schema.1", "semaprax.schema.v2": "spx.schema.2"}


def pack(report):
    rows = report["errors"]
    expect(rows[:3] == STANDARD, "standard-codes")
    # Most rules have the same name as the final JSON Pointer component.
    entries = [
        path
        if path.startswith("/") and path.rsplit("/", 1)[1] == rule
        else [rule, path]
        for rule, path in rows[3:]
    ]
    return encode(
        [
            WIRES[report["protocol"]],
            report["binding"],
            report["schema"],
            report["source"],
            report["integer"],
            entries,
        ]
    )


def unpack(raw, binding):
    expect(type(raw) is bytes and 0 < len(raw) <= 1 << 20, "table-size")
    try:
        table = json.loads(raw.decode("ascii"))
        expect(
            type(table) is list and len(table) == 6 and table[0] in WIRES.values(),
            "table",
        )
        _, claimed, schema, source, integer, entries = table
        expect(
            all(
                type(h) is str and re.fullmatch("sha256:[0-9a-f]{64}", h)
                for h in table[1:5]
            ),
            "digest",
        )
        expect(type(entries) is list, "entries")
        rows = [row.copy() for row in STANDARD]
        for item in entries:
            if type(item) is str:
                expect(item.startswith("/"), "pointer")
                item = [item.rsplit("/", 1)[1], item]
            expect(
                type(item) is list
                and len(item) == 2
                and all(type(v) is str for v in item),
                "row",
            )
            rows.append(item)
        report = dict(
            protocol=next(p for p, wire in WIRES.items() if table[0] == wire),
            schema=schema,
            source=source,
            integer=integer,
            errors=rows,
        )
        expect(claimed == binding == digest(encode(report)), "stale")
        report["binding"] = claimed
        expect(pack(report) == raw, "noncanonical")
        return report
    except Refusal:
        raise
    except (ValueError, RecursionError):
        raise Refusal("table") from None
