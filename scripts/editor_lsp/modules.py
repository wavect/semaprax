"""Validated explicit module-group navigation over source-bound compiler reports."""

import hashlib
import re

from positions import Index
from projection import digest
from wire import compact, decode

MAX_SOURCE = 256 << 10
MAX_RESULTS = 256


class Projection(dict):
    """Ordinary projection mapping with private exact-source bindings."""

    def __init__(self, value, sources):
        super().__init__(value)
        self.sources = tuple(digest(s) for s in sources)
        self.seal = digest(compact(value))


def _int(value):
    return type(value) is int


def validate(
    sources: list[bytes],
    request: bytes,
    envelope: dict,
    *,
    _project=False,
    _wide=False,
    _members=False,
):
    """Return a source-bound projection, None for refusal, or raise ValueError."""
    try:
        if (
            type(sources) is not list
            or not (1 if _project else 2) <= len(sources) <= 16
            or any(type(s) is not bytes for s in sources)
            or any(len(s) > MAX_SOURCE for s in sources)
            or sum(map(len, sources))
            > ((2 << 20) if _project and _wide else MAX_SOURCE)
            or type(request) is not bytes
        ):
            raise ValueError("invalid module group")
        texts = [s.decode("utf-8") for s in sources]
        if decode(request) != {"modules": texts}:
            raise ValueError("request does not match modules")
        if (
            type(envelope) is not dict
            or set(envelope) != {"schema", "request", "projection"}
            or envelope["schema"] != "semaprax.editor-modules.v1"
            or envelope["request"] != digest(request)
        ):
            raise ValueError("invalid module envelope")
        report = envelope["projection"]
        if report is None:
            return None
        # Only a project report has methods, and records that call functions.
        extra = {"records"} if _members else set()
        if (
            type(report) is not dict
            or set(report) != {"functions", "calls", "imports"} | extra
        ):
            raise ValueError("invalid projection")
        indexes = [Index(s, "utf-8") for s in sources]
        funcs = {}
        all_spans = [set() for _ in sources]

        def base(row, keys, previous):
            if (
                type(row) is not dict
                or set(row) != keys
                or not _int(row["doc"])
                or not 0 <= row["doc"] < len(sources)
                or not _int(row["start"])
                or not _int(row["end"])
            ):
                raise ValueError("invalid row")
            d, start, end = row["doc"], row["start"], row["end"]
            if not (0 <= start < end <= len(sources[d])) or (d, start) <= previous:
                raise ValueError("invalid ordering or span")
            indexes[d].range(start, end)
            return d, start, end

        def token(d, a, b, name):
            if (
                type(name) is not str
                or not re.fullmatch(r"[A-Za-z_][A-Za-z_0-9]*", name)
                or len(name.encode("utf-8")) > 128
                or sources[d][a:b] != name.encode("utf-8")
                or (a, b) in all_spans[d]
                or (
                    a > 0
                    and (
                        chr(sources[d][a - 1]).isascii()
                        and (
                            chr(sources[d][a - 1]).isalnum() or sources[d][a - 1] == 95
                        )
                    )
                )
                or (
                    b < len(sources[d])
                    and (
                        chr(sources[d][b]).isascii()
                        and (chr(sources[d][b]).isalnum() or sources[d][b] == 95)
                    )
                )
            ):
                raise ValueError("invalid name token")
            indexes[d].range(a, b)
            all_spans[d].add((a, b))

        rows = report["functions"]
        if type(rows) is not list or len(rows) > 4096:
            raise ValueError("function limit")
        previous = (-1, -1)
        ends = [-1] * len(sources)
        starts = [len(v) for v in sources]
        names = set()
        for row in rows:
            keys = {"doc", "id", "name", "start", "end", "name_start", "name_end"}
            method = _members and type(row) is dict and "owner" in row
            d, a, b = base(row, keys | {"owner"} if method else keys, previous)
            ident, ns, ne = row["id"], row["name_start"], row["name_end"]
            if method and (type(row["owner"]) is not str or not row["owner"]):
                raise ValueError("invalid method owner")
            # A method has its name in its class only.
            scope = (d, row["owner"], row["name"]) if method else (d, row["name"])
            if (
                type(ident) is not str
                or not ident
                or len(ident.encode()) > 256
                or any(ord(c) < 32 or 127 <= ord(c) <= 159 for c in ident)
                or scope in names
                or ident in funcs
                or not _int(ns)
                or not _int(ne)
                or not (a <= ns < ne <= b)
                or a < ends[d]
            ):
                raise ValueError("invalid function")
            token(d, ns, ne, row["name"])
            funcs[ident] = row
            ends[d] = b
            starts[d] = min(starts[d], a)
            names.add(scope)
            previous = (d, a)
        imports = report["imports"]
        if type(imports) is not list or len(imports) > 4096:
            raise ValueError("import limit")
        aliases = {}
        previous = (-1, -1)
        for row in imports:
            d, a, b = base(row, {"doc", "target", "name", "start", "end"}, previous)
            target = row["target"]
            if (
                type(target) is not str
                or target not in funcs
                or funcs[target]["doc"] == d
                or (d, target) in aliases
                or (d, row["name"]) in names
                or b > starts[d]
            ):
                raise ValueError("invalid import target")
            token(d, a, b, row["name"])
            aliases[(d, target)] = row["name"]
            names.add((d, row["name"]))
            previous = (d, a)
        callers = dict(funcs)
        records = report["records"] if _members else []
        if type(records) is not list or len(records) > 4096:
            raise ValueError("record limit")
        previous = (-1, -1)
        for row in records:
            d, a, b = base(
                row,
                {"doc", "id", "name", "start", "end", "name_start", "name_end"},
                previous,
            )
            ident, ns, ne = row["id"], row["name_start"], row["name_end"]
            if (
                type(ident) is not str
                or not 0 < len(ident.encode()) <= 256
                or ident in callers
                or not _int(ns)
                or not _int(ne)
                or not (a <= ns < ne <= b)
            ):
                raise ValueError("invalid record")
            token(d, ns, ne, row["name"])
            callers[ident] = row
            previous = (d, a)
        calls = report["calls"]
        if type(calls) is not list or len(calls) > 32768:
            raise ValueError("call limit")
        previous = (-1, -1)
        for row in calls:
            d, a, b = base(
                row, {"doc", "caller", "target", "name", "start", "end"}, previous
            )
            caller, target = row["caller"], row["target"]
            if (
                type(caller) is not str
                or type(target) is not str
                or caller not in callers
                or target not in funcs
                or callers[caller]["doc"] != d
                or not (callers[caller]["start"] <= a < b <= callers[caller]["end"])
            ):
                raise ValueError("invalid call owner")
            # A method keeps its own name in every source.
            if funcs[target]["doc"] == d or "owner" in funcs[target]:
                if row["name"] != funcs[target]["name"]:
                    raise ValueError("invalid local call")
            elif aliases.get((d, target)) != row["name"]:
                raise ValueError("unbound cross-module call")
            token(d, a, b, row["name"])
            previous = (d, a)
        for spans in all_spans:
            ordered = sorted(spans)
            if any(ordered[i][1] > ordered[i + 1][0] for i in range(len(ordered) - 1)):
                raise ValueError("overlapping tokens")
        return Projection(report, sources)
    except (KeyError, TypeError, UnicodeError, RecursionError, OverflowError) as exc:
        raise ValueError("invalid module projection") from exc


def validate_review(
    sources: list[bytes], request: bytes, envelope: dict, *, _project=False, _wide=False
):
    """Validate the review receipt and retain its exact group binding."""
    try:
        if (
            type(sources) is not list
            or not (1 if _project else 2) <= len(sources) <= 16
            or any(type(s) is not bytes for s in sources)
            or any(len(s) > MAX_SOURCE for s in sources)
            or sum(map(len, sources))
            > ((2 << 20) if _project and _wide else MAX_SOURCE)
            or type(request) is not bytes
            or decode(request) != {"moduleReview": [s.decode("utf-8") for s in sources]}
            or type(envelope) is not dict
            or set(envelope) != {"schema", "request", "projection", "diagnostics"}
            or envelope["schema"] != "semaprax.editor-module-review.v2"
            or envelope["request"] != digest(request)
        ):
            raise ValueError("invalid review envelope")
        diagnostics = envelope["diagnostics"]
        if type(diagnostics) is not list or len(diagnostics) > 16:
            raise ValueError("invalid diagnostics")
        indexes = [Index(s, "utf-8") for s in sources]
        for row in diagnostics:
            if (
                type(row) is not dict
                or set(row) != {"doc", "code", "message", "start", "end"}
                or type(row["code"]) is not str
                or not re.fullmatch(r"SPX-[A-Za-z0-9-]{1,120}", row["code"])
                or type(row["message"]) is not str
                or len(row["message"].encode("utf-8")) > 512
            ):
                raise ValueError("invalid diagnostic")
            d, a, b = row["doc"], row["start"], row["end"]
            if d is not None and (not _int(d) or not 0 <= d < len(sources)):
                raise ValueError("invalid diagnostic document")
            if a is None or b is None:
                if a is not None or b is not None:
                    raise ValueError("invalid diagnostic location")
            else:
                if (
                    d is None
                    or not _int(a)
                    or not _int(b)
                    or not 0 <= a <= b <= len(sources[d])
                ):
                    raise ValueError("invalid diagnostic location")
                indexes[d].range(a, b)
        report = envelope["projection"]
        if report is None:
            return None, diagnostics
        if (
            diagnostics
            or type(report) is not dict
            or set(report)
            != {"functions", "calls", "imports", "references", "indirect"}
        ):
            raise ValueError("invalid review projection")
        legacy = {key: report[key] for key in ("functions", "calls", "imports")}
        legacy_request = compact({"modules": [s.decode("utf-8") for s in sources]})
        validate(
            sources,
            legacy_request,
            {
                "schema": "semaprax.editor-modules.v1",
                "request": digest(legacy_request),
                "projection": legacy,
            },
        )
        funcs = {f["id"]: f for f in report["functions"]}
        aliases = {(r["doc"], r["target"]): r["name"] for r in report["imports"]}
        spans = [
            [
                (f["name_start"], f["name_end"])
                for f in report["functions"]
                if f["doc"] == d
            ]
            + [
                (r["start"], r["end"])
                for key in ("imports", "calls")
                for r in report[key]
                if r["doc"] == d
            ]
            for d in range(len(sources))
        ]
        references = set()
        alternatives = 0
        for key in ("references", "indirect"):
            chosen = {"target"} if key == "references" else {"targets", "resolution"}
            rows = report[key]
            if type(rows) is not list or len(rows) > 32768:
                raise ValueError("invalid value site count")
            previous = (-1, -1)
            for row in rows:
                if (
                    type(row) is not dict
                    or set(row) != {"doc", "caller", "name", "start", "end"} | chosen
                ):
                    raise ValueError("invalid value site")
                d, a, b = row["doc"], row["start"], row["end"]
                caller, name = row["caller"], row["name"]
                targets = [row["target"]] if key == "references" else row["targets"]
                if (
                    not _int(d)
                    or not 0 <= d < len(sources)
                    or not _int(a)
                    or not _int(b)
                    or not 0 <= a < b <= len(sources[d])
                    or (d, a) <= previous
                    or type(caller) is not str
                    or caller not in funcs
                    or type(targets) is not list
                    or any(type(t) is not str or t not in funcs for t in targets)
                    or funcs[caller]["doc"] != d
                    or not funcs[caller]["start"] <= a < b <= funcs[caller]["end"]
                    or type(name) is not str
                    or not re.fullmatch(r"[A-Za-z_][A-Za-z_0-9]*", name)
                    or len(name.encode()) > 128
                    or sources[d][a:b] != name.encode()
                    or (
                        a
                        and (
                            sources[d][a - 1 : a].isalnum()
                            or sources[d][a - 1 : a] == b"_"
                        )
                    )
                    or (
                        b < len(sources[d])
                        and (
                            sources[d][b : b + 1].isalnum()
                            or sources[d][b : b + 1] == b"_"
                        )
                    )
                ):
                    raise ValueError("invalid value span")
                indexes[d].range(a, b)
                if key == "references":
                    target = targets[0]
                    expected = (
                        funcs[target]["name"]
                        if funcs[target]["doc"] == d
                        else aliases.get((d, target))
                    )
                    if name != expected:
                        raise ValueError("unbound function reference")
                    references.add((d, caller, target))
                else:
                    # Only a dynamic row may have an incomplete target list.
                    complete = {0: None, 1: "exact"}.get(len(targets), "possible")
                    if row["resolution"] not in ("dynamic", complete) or (
                        type(row["resolution"]) is not str
                    ):
                        raise ValueError("invalid indirect resolution")
                    if any(
                        x.encode() >= y.encode() for x, y in zip(targets, targets[1:])
                    ):
                        raise ValueError("unordered indirect targets")
                    if any((d, caller, t) not in references for t in targets):
                        raise ValueError("unbound indirect call")
                    alternatives += len(targets)
                    if alternatives > 32768:
                        raise ValueError("indirect target limit")
                spans[d].append((a, b))
                previous = (d, a)
        if sum(len(report[k]) for k in ("calls", "indirect", "references")) > 32768:
            raise ValueError("combined call site limit")
        for items in spans:
            items.sort()
            if any(items[i][1] > items[i + 1][0] for i in range(len(items) - 1)):
                raise ValueError("overlapping sites")
        return Projection(report, sources), diagnostics
    except (KeyError, TypeError, UnicodeError, RecursionError, OverflowError) as exc:
        raise ValueError("invalid module review") from exc


def targets_of(row):
    """Known target IDs. An indirect row can have none, one or several."""
    return row["targets"] if "targets" in row else [row["target"]]


def _same(a, b):
    if type(a) is not type(b):
        return False
    if type(a) is dict:
        return a.keys() == b.keys() and all(_same(a[k], b[k]) for k in a)
    if type(a) is list:
        return len(a) == len(b) and all(_same(x, y) for x, y in zip(a, b))
    return a == b


def answer(
    docs: dict,
    projection,
    encoding,
    uri,
    method,
    params,
    *,
    hierarchical=False,
    symbol_limit=MAX_RESULTS,
    strict=False,
):
    """Return LSP results from one validated, current and ordered snapshot group."""
    empty = (
        []
        if method
        in (
            "textDocument/references",
            "textDocument/documentHighlight",
            "textDocument/documentSymbol",
            "workspace/symbol",
            "textDocument/prepareCallHierarchy",
            "callHierarchy/incomingCalls",
            "callHierarchy/outgoingCalls",
        )
        else None
    )
    try:
        return _answer(
            docs,
            projection,
            encoding,
            uri,
            method,
            params,
            hierarchical,
            empty,
            symbol_limit,
            strict,
        )
    except (
        ValueError,
        KeyError,
        TypeError,
        AttributeError,
        UnicodeError,
        RecursionError,
        OverflowError,
    ):
        if strict:
            raise ValueError("invalid module snapshot")
        return empty


def _answer(
    docs,
    projection,
    encoding,
    uri,
    method,
    params,
    hierarchical,
    empty,
    symbol_limit,
    strict,
):
    if (
        type(docs) is not dict
        or not 2 <= len(docs) <= 16
        or not isinstance(projection, Projection)
        or type(params) is not dict
        or type(hierarchical) is not bool
    ):
        if strict:
            raise ValueError("stale module snapshot")
        return empty
    uris = list(docs)
    if any(type(u) is not str or not u for u in uris):
        if strict:
            raise ValueError("stale module snapshot")
        return empty
    values = list(docs.values())
    if (
        any(
            type(d.source) is not bytes
            or type(d.version) is not int
            or type(d.epoch) is not int
            for d in values
        )
        or tuple(digest(d.source) for d in values) != projection.sources
        or digest(compact(dict(projection))) != projection.seal
    ):
        if strict:
            raise ValueError("stale module snapshot")
        return empty
    # Revalidate the inventory, including changes to the mutable projection.
    sources = [d.source for d in values]
    if "references" in projection:
        wire = compact({"moduleReview": [s.decode("utf-8") for s in sources]})
        report, _ = validate_review(
            sources,
            wire,
            {
                "schema": "semaprax.editor-module-review.v2",
                "request": digest(wire),
                "projection": dict(projection),
                "diagnostics": [],
            },
        )
    else:
        wire = compact({"modules": [s.decode("utf-8") for s in sources]})
        report = validate(
            sources,
            wire,
            {
                "schema": "semaprax.editor-modules.v1",
                "request": digest(wire),
                "projection": dict(projection),
            },
        )
    references = report.get("references", [])
    indirect = report.get("indirect", [])
    indexes = [Index(d.source, encoding) for d in values]
    funcs = {f["id"]: f for f in report["functions"]}
    group = hashlib.sha256(
        compact(
            [[u, d.version, d.epoch, digest(d.source)] for u, d in zip(uris, values)]
        )
    ).hexdigest()

    def loc(row, name=False):
        a, b = (
            (row["name_start"], row["name_end"]) if name else (row["start"], row["end"])
        )
        return {"uri": uris[row["doc"]], "range": indexes[row["doc"]].range(a, b)}

    def item(f):
        return {
            "name": f["name"],
            "kind": 12,
            "uri": uris[f["doc"]],
            "range": loc(f)["range"],
            "selectionRange": loc(f, True)["range"],
            "data": {"id": f["id"], "group": group},
        }

    if method == "workspace/symbol":
        query = params.get("query")
        if type(query) is not str or len(query.encode()) > 4096:
            return empty
        query = query.casefold()
        return [
            {"name": f["name"], "kind": 12, "location": loc(f, True)}
            for f in report["functions"]
            if query in f["name"].casefold() or query in f["id"].casefold()
        ][:symbol_limit]
    if method in ("callHierarchy/incomingCalls", "callHierarchy/outgoingCalls"):
        incoming = method == "callHierarchy/incomingCalls"
        given = params.get("item")
        if type(given) is not dict or type(given.get("data")) is not dict:
            return empty
        ident = given["data"].get("id")
        if (
            type(ident) is not str
            or ident not in funcs
            or not _same(given, item(funcs[ident]))
        ):
            return empty
        groups = {}
        for call in sorted(
            report["calls"] + indirect, key=lambda r: (r["doc"], r["start"])
        ):
            known = targets_of(call)
            if ident in known if incoming else call["caller"] == ident:
                for other in [call["caller"]] if incoming else known:
                    groups.setdefault(other, []).append(loc(call)["range"])
        return [
            (
                {"from": item(funcs[k]), "fromRanges": v}
                if incoming
                else {"to": item(funcs[k]), "fromRanges": v}
            )
            for k, v in groups.items()
        ]
    if (
        type(uri) is not str
        or uri not in docs
        or type(params.get("textDocument")) is not dict
        or params["textDocument"].get("uri") != uri
    ):
        return empty
    d = uris.index(uri)
    if method == "textDocument/documentSymbol":
        rows = [f for f in report["functions"] if f["doc"] == d]
        if hierarchical:
            return [
                {
                    "name": f["name"],
                    "kind": 12,
                    "range": loc(f)["range"],
                    "selectionRange": loc(f, True)["range"],
                    "children": [],
                }
                for f in rows
            ]
        return [{"name": f["name"], "kind": 12, "location": loc(f, True)} for f in rows]
    offset = indexes[d].offset(params["position"])
    idents = next(
        (
            [f["id"]]
            for f in report["functions"]
            if f["doc"] == d and f["name_start"] <= offset < f["name_end"]
        ),
        None,
    )
    resolution = "exact"
    if idents is None:
        site = next(
            (
                r
                for r in report["imports"] + report["calls"] + references + indirect
                if r["doc"] == d and r["start"] <= offset < r["end"]
            ),
            None,
        )
        if site is None:
            return empty
        idents = targets_of(site)
        resolution = site.get("resolution", "exact")
    if method == "textDocument/definition":
        # LSP cannot mark a location list as incomplete. Hover names the
        # known targets of a dynamic call instead.
        if resolution == "dynamic":
            return empty
        found = [loc(funcs[i], True) for i in idents]
        return found[0] if resolution == "exact" else found
    if method == "textDocument/hover" and resolution != "exact":
        kind = (
            "Possible targets" if resolution == "possible" else "Dynamic target. Known"
        )
        rows = [f"{funcs[i]['name']} ({i})" for i in idents[:16]]
        if len(idents) > 16:
            rows.append(f"{len(idents) - 16} more")
        value = "\n".join([f"{kind}: {len(idents)}", *rows])
        return {"contents": {"kind": "plaintext", "value": value}}
    if method == "textDocument/hover":
        ident = idents[0]
        f = funcs[ident]
        count = sum(c["target"] == ident for c in report["calls"])
        return {
            "contents": {
                "kind": "plaintext",
                "value": f"{f['name']} ({ident})\nDirect uses: {count}",
            }
        }
    if method == "textDocument/prepareCallHierarchy":
        return [item(funcs[i]) for i in idents]
    selected = set(idents)
    if method == "textDocument/references":
        context = params.get("context")
        if (
            type(context) is not dict
            or type(context.get("includeDeclaration")) is not bool
        ):
            return empty
        refs = [
            (r["doc"], r["start"], loc(r))
            for r in report["calls"] + references + indirect
            if not selected.isdisjoint(targets_of(r))
        ]
        if context["includeDeclaration"]:
            refs += [
                (funcs[i]["doc"], funcs[i]["name_start"], loc(funcs[i], True))
                for i in idents
            ] + [
                (r["doc"], r["start"], loc(r))
                for r in report["imports"]
                if r["target"] in selected
            ]
        return [x[2] for x in sorted(refs, key=lambda x: (x[0], x[1]))]
    if method == "textDocument/documentHighlight":
        refs = [
            (r["start"], loc(r)["range"])
            for r in report["calls"] + report["imports"] + references + indirect
            if r["doc"] == d and not selected.isdisjoint(targets_of(r))
        ]
        refs += [
            (funcs[i]["name_start"], loc(funcs[i], True)["range"])
            for i in idents
            if funcs[i]["doc"] == d
        ]
        return [{"range": x[1], "kind": 1} for x in sorted(refs, key=lambda x: x[0])]
    return empty
