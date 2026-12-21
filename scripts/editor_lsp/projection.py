"""Lossless compiler brief rows for a caller retaining URI, version and source."""

import hashlib
from positions import Index
from wire import compact, require


def digest(source):
    return "sha256:" + hashlib.sha256(source).hexdigest()


def publish(uri, version, source, rows, encoding):
    index = Index(source, encoding)
    return _publish_indexed(uri, version, source, rows, index)


def _publish_indexed(uri, version, source, rows, index):
    # Only an index built from this exact immutable source may be reused.
    require(type(index) is Index and index._source is source)
    fingerprint = digest(source)
    diagnostics = []
    for row in rows:
        loc = row["location"]
        span = None if loc is None else [loc["start"], loc["end"]]
        diagnostics.append(
            dict(
                source="semaprax",
                severity={"error": 1, "warning": 2}[row["severity"]],
                code=row["code"],
                message=row["message"],
                range=index.range(*(span or [0, 0])),
                data=dict(
                    source=fingerprint, version=version, span=span, help=row["help"]
                ),
            )
        )
    return dict(
        jsonrpc="2.0",
        method="textDocument/publishDiagnostics",
        params=dict(uri=uri, version=version, diagnostics=diagnostics),
    )


def brief(message, uri, version, source, encoding="utf-16"):
    """For the ordered editor connection only. A clear has no source evidence."""
    require(
        type(message) is dict
        and message.get("jsonrpc") == "2.0"
        and message.get("method") == "textDocument/publishDiagnostics"
        and "id" not in message
    )
    params = message.get("params")
    require(
        type(params) is dict
        and type(uri) is str
        and uri
        and params.get("uri") == uri
        and type(version) is int
        and type(params.get("version")) is int
        and params["version"] == version
    )
    diagnostics = params.get("diagnostics")
    require(type(diagnostics) is list and len(source) <= 262144)
    index = Index(source, encoding)
    fingerprint = digest(source)
    result = [0]
    for diagnostic in diagnostics:
        require(type(diagnostic) is dict and diagnostic.get("source") == "semaprax")
        data = diagnostic.get("data")
        severity = diagnostic.get("severity")
        code, text = diagnostic.get("code"), diagnostic.get("message")
        require(
            type(data) is dict
            and data.get("source") == fingerprint
            and type(data.get("version")) is int
            and data["version"] == version
            and type(severity) is int
            and severity in (1, 2)
            and type(code) is str
            and code
            and type(text) is str
            and "span" in data
            and "help" in data
            and (data["help"] is None or type(data["help"]) is str)
        )
        span = data["span"]
        require(
            span is None
            or type(span) is list
            and len(span) == 2
            and all(type(x) is int for x in span)
        )
        bounds = diagnostic.get("range")
        require(type(bounds) is dict and bounds == index.range(*(span or [0, 0])))
        for field in ("start", "end"):
            index.offset(bounds[field])
        if severity == 1:
            result[0] = 1
        result.append(["error" if severity == 1 else "warning", code, span, text])
    return compact(result) + b"\n"
