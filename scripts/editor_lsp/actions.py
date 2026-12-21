"""Offer only source-bound, compiler-checked, versioned repair batches."""

import importlib.util
import subprocess
from pathlib import Path

from positions import Index, MAX_SOURCE
import projection
from wire import decode

_spec = importlib.util.spec_from_file_location(
    "editor_lsp_resident",
    Path(__file__).resolve().parents[1] / "check_edits" / "resident.py",
)
_resident = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_resident)
FIX_ALL = "source.fixAll.semaprax"
_ALLOWED = {"SPX-P001", "SPX-P106", "SPX-P003", "SPX-T232", "SPX-T215", "SPX-T250"}


def supports_fix_all(text):
    value = text
    for key in ("codeAction", "codeActionLiteralSupport", "codeActionKind", "valueSet"):
        if type(value) is not dict:
            return False
        value = value.get(key)
    return (
        type(value) is list and all(type(k) is str for k in value) and FIX_ALL in value
    )


def _intersects(a, b, c, d):
    # Cursor requests may select a boundary, including zero-width diagnostics.
    if a == b:
        return c <= a <= d
    if c == d:
        return a <= c <= b
    return a < d and c < b


def offer(
    compiler: Path,
    scratch: Path,
    source: bytes,
    encoding: str,
    publication: dict,
    params: dict,
    *,
    fix_all_version: int | None = None,
) -> list:
    """Return a complete checked edit or no action when any evidence is uncertain."""
    try:
        return _offer(
            compiler, scratch, source, encoding, publication, params, fix_all_version
        )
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


def _preview(compiler, scratch, source, report, candidate):
    before, after = projection.digest(source), report["candidate_sha256"]
    # A JSON string can expand by six bytes per byte of control characters.
    rc, raw = _resident.invoke(
        [str(compiler), "editor-buffer", "preview", before, after],
        source,
        scratch,
        6 * MAX_SOURCE + 1024,
    )
    if rc != 0 or not raw.endswith(b"\n") or raw.count(b"\n") != 1:
        return False
    doc = decode(raw)
    expected = dict(
        schema="semaprax.editor-buffer.v1",
        operation="preview",
        source_sha256=before,
        projection=dict(
            status="valid",
            candidate_sha256=after,
            source=candidate.decode(),
            warnings=report["candidate_warnings"],
        ),
    )
    return doc == expected and type(doc["projection"]["warnings"]) is int


def _offer(compiler, scratch, source, encoding, publication, params, fix_all_version):
    if (
        type(params) is not dict
        or type(params.get("textDocument")) is not dict
        or type(params.get("context")) is not dict
    ):
        return []
    uri = params["textDocument"].get("uri")
    pub = publication["params"]
    version = pub["version"]
    projection.brief(publication, uri, version, source, encoding)
    if type(uri) is not str or not uri or type(version) is not int:
        return []
    context = params["context"]
    selected = context.get("diagnostics")
    only = context.get("only")
    whole = only == [FIX_ALL]
    if type(selected) is not list or len(selected) > 128:
        return []
    if whole:
        requested_version = params["textDocument"].get("version", version)
        if (
            type(fix_all_version) is not int
            or fix_all_version != version
            or type(requested_version) is not int
            or requested_version != version
        ):
            return []
    elif not selected or (
        only is not None
        and (
            type(only) is not list
            or not all(type(x) is str for x in only)
            or FIX_ALL in only
            or not any(x in ("", "quickfix") for x in only)
        )
    ):
        return []
    index = Index(source, encoding)
    requested = params["range"]
    if type(requested) is not dict or set(requested) != {"start", "end"}:
        return []
    start, end = index.offset(requested["start"]), index.offset(requested["end"])
    if start > end:
        return []
    published = pub["diagnostics"]
    if whole and (
        not 1 <= len(published) <= 128
        or any(
            row["severity"] != 1
            or row["code"] not in _ALLOWED
            or row["data"]["span"] is None
            or "lintEpoch" in row["data"]
            for row in published
        )
    ):
        return []
    matched = []
    # Python equality aliases True and 1. Check the echoed rows with strict
    # scalar types as well as equality to the current publication.
    projection.brief(
        {**publication, "params": {**pub, "diagnostics": selected}},
        uri,
        version,
        source,
        encoding,
    )
    for diagnostic in selected:
        if type(diagnostic) is not dict or diagnostic not in published:
            return []
        if whole:
            if diagnostic in matched:
                return []
            matched.append(diagnostic)
            continue
        span = diagnostic["data"]["span"]
        if (
            span is not None
            and diagnostic["code"] in _ALLOWED
            and _intersects(start, end, *span)
        ):
            matched.append(diagnostic)
    if whole:
        matched = published
    if not matched:
        return []
    _resident.regular(compiler)
    if not scratch.is_absolute() or not scratch.is_dir():
        return []
    rc, raw = _resident.invoke(
        [str(compiler), "editor-buffer", "suggest", "65536"], source, scratch, 65536
    )
    if rc != 0 or not raw.endswith(b"\n") or raw.count(b"\n") != 1:
        return []
    doc = decode(raw)
    if (
        type(doc) is not dict
        or set(doc) != {"schema", "operation", "source_sha256", "projection"}
        or doc["schema"] != "semaprax.editor-buffer.v1"
        or doc["operation"] != "suggest"
        or doc["source_sha256"] != projection.digest(source)
    ):
        return []
    report = doc["projection"]
    if (
        type(report) is not dict
        or report.get("status") != "rejected"
        or report.get("outcome") != "checked"
        or type(report.get("rounds")) is not int
        or not 1 <= report["rounds"] <= 12
        or type(report.get("candidate_warnings")) is not int
        or report["candidate_warnings"] < 0
    ):
        return []
    edits = report.get("edits")
    if type(edits) is not list or not 1 <= len(edits) <= 128:
        return []
    codes = {d["code"] for d in published}
    if not any(
        d["code"] in {e[3] for e in edits if type(e) is list and len(e) == 4}
        for d in matched
    ):
        return []
    converted, pieces = [], []
    cursor, last_start = 0, -1
    for edit in edits:
        if type(edit) is not list or len(edit) != 4:
            return []
        a, b, text, code = edit
        if (
            type(a) is not int
            or type(b) is not int
            or type(text) is not str
            or type(code) is not str
            or code not in _ALLOWED
            or code not in codes
            or not (last_start < a and cursor <= a <= b <= len(source))
        ):
            return []
        replacement = text.encode("utf-8")
        converted.append({"range": index.range(a, b), "newText": text})
        pieces.extend((source[cursor:a], replacement))
        cursor, last_start = b, a
    pieces.append(source[cursor:])
    candidate = b"".join(pieces)
    if len(candidate) > MAX_SOURCE or projection.digest(candidate) != report.get(
        "candidate_sha256"
    ):
        return []
    candidate.decode("utf-8")
    if whole and (
        codes != {edit[3] for edit in edits}
        or not _preview(compiler, scratch, source, report, candidate)
    ):
        return []
    return [
        {
            "title": "Apply all checked SEMAPRAX repairs"
            if whole
            else "Apply checked SEMAPRAX repairs",
            "kind": FIX_ALL if whole else "quickfix",
            **({} if whole else {"diagnostics": matched}),
            "edit": {
                "documentChanges": [
                    {
                        "textDocument": {"uri": uri, "version": version},
                        "edits": converted,
                    }
                ]
            },
        }
    ]
