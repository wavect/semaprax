"""Convert a checked, source-bound formatter receipt into LSP text edits."""

from pathlib import Path
import subprocess

import actions
from positions import Index, MAX_SOURCE
from projection import digest
from wire import decode


def answer(compiler: Path, scratch: Path, source: bytes, encoding: str) -> list:
    try:
        return _answer(compiler, scratch, source, encoding)
    except (
        ValueError,
        TypeError,
        KeyError,
        OSError,
        UnicodeError,
        RecursionError,
        OverflowError,
        subprocess.SubprocessError,
    ):
        return []


def _answer(compiler, scratch, source, encoding):
    index = Index(source, encoding)
    actions._resident.regular(compiler)
    if not scratch.is_absolute() or not scratch.is_dir():
        return []
    rc, raw = actions._resident.invoke(
        [str(compiler), "editor-buffer", "format-edits"], source, scratch, 65536
    )
    if rc != 0 or not raw.endswith(b"\n") or raw.count(b"\n") != 1:
        return []
    doc = decode(raw)
    if (
        type(doc) is not dict
        or set(doc) != {"schema", "operation", "source_sha256", "projection"}
        or doc["schema"] != "semaprax.editor-buffer.v1"
        or doc["operation"] != "format-edits"
        or doc["source_sha256"] != digest(source)
    ):
        return []
    report = doc["projection"]
    if (
        type(report) is not dict
        or set(report)
        != {
            "schema",
            "checked",
            "canonical",
            "max_replacement_bytes",
            "max_edits",
            "changes",
        }
        or report["schema"] != "semaprax.fmt-edits.v1"
        or type(report["checked"]) is not int
        or report["checked"] != 1
        or type(report["canonical"]) is not bool
        or type(report["max_replacement_bytes"]) is not int
        or report["max_replacement_bytes"] != 4096
        or type(report["max_edits"]) is not int
        or report["max_edits"] != 64
        or type(report["changes"]) is not list
    ):
        return []
    rows = report["changes"]
    if report["canonical"]:
        return []
    if len(rows) != 1:
        return []
    row = rows[0]
    if (
        type(row) is not dict
        or set(row)
        != {
            "path",
            "line",
            "source_sha256",
            "canonical_sha256",
            "mode",
            "replacement_bytes",
            "edits",
        }
        or row["path"] != "editor.spx"
        or type(row["line"]) is not int
        or row["line"] < 1
        or row["source_sha256"] != digest(source)
        or row["mode"] not in ("range", "lines")
        or type(row["replacement_bytes"]) is not int
        or not 0 <= row["replacement_bytes"] <= 4096
        or type(row["edits"]) is not list
        or not 1 <= len(row["edits"]) <= 64
        or (row["mode"] == "range" and len(row["edits"]) != 1)
    ):
        return []
    edits, pieces = [], []
    cursor, last_start, inserted = 0, -1, 0
    representable = True
    for edit in row["edits"]:
        if type(edit) is not list or len(edit) != 3:
            return []
        start, end, text = edit
        if (
            type(start) is not int
            or type(end) is not int
            or type(text) is not str
            or not last_start < start
            or not cursor <= start <= end <= len(source)
            or any(i < len(source) and source[i] & 0xC0 == 0x80 for i in (start, end))
        ):
            return []
        replacement = text.encode("utf-8")
        inserted += len(replacement)
        if inserted > 4096:
            return []
        pieces.extend((source[cursor:start], replacement))
        try:
            edits.append({"range": index.range(start, end), "newText": text})
        except ValueError:
            # LSP cannot address the byte between CR and LF. Reconstruct the
            # verified whole document and offer one representable replacement.
            representable = False
        cursor, last_start = end, start
    pieces.append(source[cursor:])
    candidate = b"".join(pieces)
    if (
        inserted != row["replacement_bytes"]
        or len(candidate) > MAX_SOURCE
        or digest(candidate) != row["canonical_sha256"]
        or candidate == source
    ):
        return []
    candidate.decode("utf-8")
    if not representable:
        return [
            {"range": index.range(0, len(source)), "newText": candidate.decode("utf-8")}
        ]
    return edits
