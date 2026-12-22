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


WIRES = {
    "semaprax.schema.v1": "spx.schema.1",
    "semaprax.schema.v2": "spx.schema.2",
    "semaprax.schema.v3": "spx.schema.3",
    "semaprax.schema.v4": "spx.schema.4",
    "semaprax.schema.v5": "spx.schema.5",
    "semaprax.schema.v6": "spx.schema.6",
    "semaprax.schema.v7": "spx.schema.7",
}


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
            *(
                [report["support"]]
                if report["protocol"]
                in (
                    "semaprax.schema.v3",
                    "semaprax.schema.v4",
                    "semaprax.schema.v5",
                    "semaprax.schema.v6",
                    "semaprax.schema.v7",
                )
                else []
            ),
            entries,
        ]
    )


def unpack(raw, binding):
    expect(type(raw) is bytes and 0 < len(raw) <= 1 << 20, "table-size")
    try:
        table = json.loads(raw.decode("ascii"))
        expect(
            type(table) is list and len(table) in (6, 7) and table[0] in WIRES.values(),
            "table",
        )
        structural = table[0] in (
            "spx.schema.3",
            "spx.schema.4",
            "spx.schema.5",
            "spx.schema.6",
            "spx.schema.7",
        )
        expect(len(table) == (7 if structural else 6), "table")
        _, claimed, schema, source, integer, *extras, entries = table
        if structural:
            support = extras[0]
            helpers = {"decimal_value.spx", "equality.spx"}
            if table[0] in ("spx.schema.6", "spx.schema.7"):
                helpers.update(("engine", "runtime.spx", "native_driver.c"))
            if table[0] == "spx.schema.7":
                helpers.add("re2-compiler")
            expect(
                type(support) is dict and set(support) == helpers,
                "support",
            )
        expect(
            all(
                type(h) is str and re.fullmatch("sha256:[0-9a-f]{64}", h)
                for h in table[1:5] + (list(support.values()) if structural else [])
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
        if structural:
            report["support"] = support
        expect(claimed == binding == digest(encode(report)), "stale")
        report["binding"] = claimed
        expect(pack(report) == raw, "noncanonical")
        return report
    except Refusal:
        raise
    except (ValueError, RecursionError):
        raise Refusal("table") from None
