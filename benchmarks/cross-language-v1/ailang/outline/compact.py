"""Price source, complete compiler response and exact compact views in bytes and tokens."""

import importlib.util
import json
from pathlib import Path

path = Path(__file__).resolve().parents[4] / "scripts/editor_lsp/compact.py"
spec = importlib.util.spec_from_file_location("outline_client", path)
client = importlib.util.module_from_spec(spec)
spec.loader.exec_module(client)
from actions import _resident
from wire import decode, require


def charge(counter, data):
    return {
        "bytes": len(data),
        "sha256": client.digest(data),
        **{name: counter.count(data, name) for name in ("cl100k_base", "o200k_base")},
    }


def measure(compiler, work, source, counter):
    rc, raw = _resident.invoke(
        [str(compiler), "editor-buffer", "outline"], source, work, client.LIMIT
    )
    require(
        rc == 0 and raw.endswith(b"\n") and raw.count(b"\n") == 1, "compiler refused"
    )
    rows = client.outline.validate(source, decode(raw))
    result = {"source": charge(counter, source), "compiler": charge(counter, raw)}
    for view, ident in (
        ("compact", None),
        ("record", "probe.item"),
        ("field", "probe.item.flag"),
    ):
        data = client.encode(source, rows, client.LIMIT, ident)
        schema, sha, owner, flat = json.loads(data)
        require(
            schema == "semaprax.compact-outline.v1"
            and sha == client.digest(source)
            and owner == ("probe.item" if view == "field" else None),
            "compact source or parent drift",
        )
        expected = []

        def check(row, parent):
            i = len(expected)
            expected.append(
                [
                    parent,
                    row["kind"],
                    row["id"],
                    row["name"],
                    row["start"],
                    row["end"],
                    row["name_start"],
                    row["name_end"],
                ]
            )
            for child in row["children"]:
                check(child, i)

        for root in {
            "compact": rows,
            "record": rows[:1],
            "field": rows[0]["children"][1:],
        }[view]:
            check(root, -1)
        require(
            flat == expected
            and len(flat) == {"compact": 8, "record": 3, "field": 1}[view],
            "compact row drift",
        )
        result[view] = charge(counter, data)
    return result
