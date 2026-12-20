"""Standalone navigation and rename backed by checked compiler call sites."""

import re
import subprocess

from positions import Index, MAX_SOURCE
from projection import digest
from wire import decode

_NAME = re.compile(r"[a-z_][a-z_0-9]*\Z")
_LIMIT = 16 << 20


def _project(compiler, scratch, source, op, *args):
    from actions import _resident

    rc, raw = _resident.invoke(
        [str(compiler), "editor-buffer", op, *args], source, scratch, _LIMIT
    )
    if rc != 0 or not raw.endswith(b"\n") or raw.count(b"\n") != 1:
        raise ValueError("compiler refused navigation")
    doc = decode(raw)
    if (
        type(doc) is not dict
        or set(doc) != {"schema", "operation", "source_sha256", "projection"}
        or doc["schema"] != "semaprax.editor-buffer.v1"
        or doc["operation"] != op
        or doc["source_sha256"] != digest(source)
        or type(doc["projection"]) is not dict
    ):
        raise ValueError("invalid navigation envelope")
    return doc["projection"]


def _sites(source, index, report):
    if (
        set(report) != {"functions", "calls"}
        or type(report["functions"]) is not list
        or type(report["calls"]) is not list
        or len(report["functions"]) > 4096
        or len(report["calls"]) > 32768
    ):
        raise ValueError("invalid inventory")
    funcs, spans = {}, set()

    def span(row, expected):
        a, b = row["start"], row["end"]
        if (
            type(a) is not int
            or type(b) is not int
            or not 0 <= a < b <= len(source)
            or source[a:b] != expected.encode("utf-8")
            or (a, b) in spans
        ):
            raise ValueError("invalid site")
        index.range(a, b)
        spans.add((a, b))
        return a, b

    prev = -1
    for f in report["functions"]:
        if (
            type(f) is not dict
            or set(f)
            not in (
                {"id", "name", "start", "end"},
                {"id", "name", "start", "end", "owner", "renamable"},
            )
            or type(f["id"]) is not str
            or not f["id"]
            or len(f["id"].encode()) > 256
            or any(ord(c) < 32 for c in f["id"])
            or f["id"] in funcs
            or type(f["name"]) is not str
            or len(f["name"].encode()) > 128
            or not _NAME.fullmatch(f["name"])
        ):
            raise ValueError("invalid function")
        if "owner" in f and (
            type(f["owner"]) is not str
            or not f["owner"]
            or f["owner"] == f["id"]
            or len(f["owner"].encode()) > 256
            or any(ord(c) < 32 for c in f["owner"])
            or type(f["renamable"]) is not bool
        ):
            raise ValueError("invalid method owner or rename eligibility")
        a, _ = span(f, f["name"])
        if a <= prev:
            raise ValueError("unordered functions")
        prev = a
        funcs[f["id"]] = f
    prev = -1
    for call in report["calls"]:
        if (
            type(call) is not dict
            or set(call) != {"caller", "target", "start", "end"}
            or type(call["caller"]) is not str
            or type(call["target"]) is not str
            or call["caller"] not in funcs
            or call["target"] not in funcs
        ):
            raise ValueError("invalid call")
        a, _ = span(call, funcs[call["target"]]["name"])
        if a <= prev:
            raise ValueError("unordered calls")
        prev = a
    ordered = sorted(spans)
    if any(ordered[i][1] > ordered[i + 1][0] for i in range(len(ordered) - 1)):
        raise ValueError("overlapping sites")
    return funcs


def validate_symbols(source, declarations, receipt):
    if (
        type(receipt) is not dict
        or set(receipt) != {"schema", "operation", "projection", "source_sha256"}
        or receipt["operation"] != "symbols"
        or receipt["schema"] != "semaprax.editor-buffer.v1"
        or receipt["source_sha256"] != digest(source)
    ):
        raise ValueError("invalid symbols envelope")
    report = receipt["projection"]
    if report is None:
        return None
    if type(report) is not dict:
        raise ValueError("invalid symbols report")
    checked_functions(source, Index(source), report, declarations)
    return report


def checked_functions(source, index, report, declarations):
    """Match the direct-call profile to exact outline identities and owner extents."""
    _sites(source, index, report)
    if type(declarations) is not list:
        raise ValueError("incomplete function inventory")
    callables = []
    for node in declarations:
        if node["kind"] == "function":
            callables.append((node, None))
        elif node["kind"] in ("record", "class"):
            for child in node["children"]:
                if child["kind"] == "field":
                    continue
                if child["kind"] != "method" or node["kind"] != "class":
                    raise ValueError("unexpected member")
                if not node["start"] <= child["start"] < child["end"] <= node["end"]:
                    raise ValueError("method outside class")
                callables.append((child, node["id"]))
        else:
            raise ValueError("unsupported call inventory")
    if len(report["functions"]) != len(callables):
        raise ValueError("incomplete function inventory")
    nodes = {}
    for site, (node, owner) in zip(report["functions"], callables, strict=True):
        expected = dict(
            id=node["id"],
            name=node["name"],
            start=node["name_start"],
            end=node["name_end"],
        )
        if owner is not None:
            expected.update(owner=owner, renamable=site.get("renamable"))
        if site != expected:
            raise ValueError("mismatched declaration")
        nodes[node["id"]] = node
    for call in report["calls"]:
        owner = nodes[call["caller"]]
        a, b = call["start"], call["end"]
        if not (owner["start"] <= a < b <= owner["end"]):
            raise ValueError("call outside owner")
        for adjacent in (source[max(0, a - 1) : a], source[b : b + 1]):
            if adjacent.isalnum() or adjacent == b"_":
                raise ValueError("partial identifier")
    return nodes


def answer(
    compiler,
    scratch,
    source: bytes,
    encoding: str,
    uri: str,
    version: int,
    method: str,
    params: dict,
    *,
    cached=None,
):
    empty = (
        []
        if method in ("textDocument/documentSymbol", "textDocument/references")
        else None
    )
    try:
        return _answer(
            compiler,
            scratch,
            source,
            encoding,
            uri,
            version,
            method,
            params,
            empty,
            cached,
        )
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        UnicodeError,
        RecursionError,
        OverflowError,
        subprocess.SubprocessError,
    ):
        return empty


def _answer(
    compiler, scratch, source, encoding, uri, version, method, params, empty, cached
):
    supported = {
        "textDocument/documentSymbol",
        "textDocument/hover",
        "textDocument/definition",
        "textDocument/references",
        "textDocument/prepareRename",
        "textDocument/rename",
    }
    if (
        method not in supported
        or type(uri) is not str
        or not uri
        or type(version) is not int
        or type(params) is not dict
        or type(params.get("textDocument")) is not dict
        or params["textDocument"].get("uri") != uri
        or type(source) is not bytes
        or len(source) > MAX_SOURCE
    ):
        return empty
    index = Index(source, encoding)
    if cached is not None and method in (
        "textDocument/hover",
        "textDocument/definition",
        "textDocument/references",
    ):
        report = cached
        funcs = {f["id"]: f for f in report["functions"]}
    else:
        from actions import _resident

        _resident.regular(compiler)
        if not scratch.is_absolute() or not scratch.is_dir():
            return empty
        report = _project(compiler, scratch, source, "symbols")
        funcs = _sites(source, index, report)
        if any("owner" in node for node in funcs.values()):
            from outline import load

            checked_functions(source, index, report, load(compiler, scratch, source))

    def location(row):
        return {"uri": uri, "range": index.range(row["start"], row["end"])}

    if method == "textDocument/documentSymbol":
        return [
            {
                "name": f["name"],
                "kind": 6 if "owner" in f else 12,
                "location": location(f),
            }
            for f in report["functions"]
        ]
    offset = index.offset(params["position"])
    selected = None
    for f in report["functions"]:
        if f["start"] <= offset < f["end"]:
            selected = f
            break
    if selected is None:
        for call in report["calls"]:
            if call["start"] <= offset < call["end"]:
                selected = funcs[call["target"]]
                break
    if selected is None:
        return empty
    calls = [c for c in report["calls"] if c["target"] == selected["id"]]
    if method == "textDocument/hover":
        owner = f"\nOwner: {selected['owner']}" if "owner" in selected else ""
        return {
            "contents": {
                "kind": "plaintext",
                "value": f"{selected['name']} ({selected['id']}){owner}\nDirect uses: {len(calls)}",
            }
        }
    if method == "textDocument/definition":
        return location(selected)
    if method == "textDocument/references":
        context = params.get("context")
        if (
            type(context) is not dict
            or type(context.get("includeDeclaration")) is not bool
        ):
            return empty
        rows = ([selected] if context["includeDeclaration"] else []) + calls
        return [location(row) for row in sorted(rows, key=lambda row: row["start"])]
    if selected["name"] == "main" or not selected.get("renamable", True):
        return empty
    if method == "textDocument/prepareRename":
        active = next(
            (row for row in [selected, *calls] if row["start"] <= offset < row["end"]),
            None,
        )
        return (
            {
                "range": index.range(active["start"], active["end"]),
                "placeholder": selected["name"],
            }
            if active
            else None
        )
    name = params.get("newName")
    if (
        type(name) is not str
        or len(name.encode("utf-8")) > 128
        or not _NAME.fullmatch(name)
        or name in ("main", selected["name"])
    ):
        return empty
    rename = _project(compiler, scratch, source, "rename", selected["id"], name)
    if (
        set(rename) != {"target", "name", "replacement", "edits", "candidate_sha256"}
        or rename["target"] != selected["id"]
        or rename["name"] != selected["name"]
        or rename["replacement"] != name
    ):
        return empty
    expected = [
        {"start": r["start"], "end": r["end"]}
        for r in sorted([selected, *calls], key=lambda row: row["start"])
    ]
    if rename["edits"] != expected or any(
        type(row["start"]) is not int or type(row["end"]) is not int
        for row in rename["edits"]
    ):
        return empty
    pieces, edits, cursor = [], [], 0
    for row in expected:
        a, b = row["start"], row["end"]
        pieces.extend((source[cursor:a], name.encode("utf-8")))
        edits.append({"range": index.range(a, b), "newText": name})
        cursor = b
    pieces.append(source[cursor:])
    candidate = b"".join(pieces)
    if len(candidate) > MAX_SOURCE or digest(candidate) != rename["candidate_sha256"]:
        return empty
    return {
        "documentChanges": [
            {"textDocument": {"uri": uri, "version": version}, "edits": edits}
        ]
    }
