"""Read-only LSP relations over verified, in-memory compiler snapshots."""

from positions import Index
from projection import digest

MAX_NODES = 4096
MAX_RESULTS = 256
_KIND = {
    "function": 12,
    "record": 23,
    "field": 8,
    "variant": 10,
    "case": 22,
    "class": 5,
    "method": 6,
    "resource": 5,
    "interface": 11,
    "import": 2,
    "protocol": 11,
    "requirement": 6,
}


def _index(doc, encoding):
    if (
        type(doc.source) is not bytes
        or type(doc.version) is not int
        or type(doc.epoch) is not int
        or doc.epoch < 0
        or type(doc.outline) is not list
    ):
        raise ValueError("invalid snapshot")
    index = Index(doc.source, encoding)
    nodes = {}

    def visit(rows, owner, lower, upper):
        if type(rows) is not list:
            raise ValueError("invalid children")
        last = lower
        for row in rows:
            if type(row) is not dict or set(row) != {
                "id",
                "name",
                "kind",
                "start",
                "end",
                "name_start",
                "name_end",
                "children",
            }:
                raise ValueError("invalid declaration")
            ident, name, kind = row["id"], row["name"], row["kind"]
            a, b, na, nb = (row[k] for k in ("start", "end", "name_start", "name_end"))
            if (
                type(ident) is not str
                or not ident
                or len(ident.encode()) > 256
                or ident in nodes
                or type(name) is not str
                or not name
                or len(name.encode()) > 128
                or type(kind) is not str
                or kind not in _KIND
                or any(type(n) is not int for n in (a, b, na, nb))
                or not (last <= a <= na < nb <= b <= upper)
                or doc.source[na:nb] != name.encode()
            ):
                raise ValueError("invalid declaration metadata")
            index.range(a, b)
            index.range(na, nb)
            nodes[ident] = (row, owner)
            if len(nodes) > MAX_NODES:
                raise ValueError("outline limit")
            visit(row["children"], name, a, b)
            last = b

    visit(doc.outline, None, 0, len(doc.source))
    return index, nodes


def _item(doc, uri, index, source_hash, node):
    return {
        "name": node["name"],
        "kind": _KIND[node["kind"]],
        "uri": uri,
        "range": index.range(node["start"], node["end"]),
        "selectionRange": index.range(node["name_start"], node["name_end"]),
        "data": {
            "uri": uri,
            "epoch": doc.epoch,
            "version": doc.version,
            "source": source_hash,
            "id": node["id"],
        },
    }


def _same(a, b):
    if type(a) is not type(b):
        return False
    if type(a) is dict:
        return a.keys() == b.keys() and all(_same(a[k], b[k]) for k in a)
    if type(a) is list:
        return len(a) == len(b) and all(_same(x, y) for x, y in zip(a, b))
    return a == b


def answer(doc, uri, encoding, method, params):
    """Return highlights or call hierarchy results; refuse stale items as []."""
    try:
        if type(uri) is not str or not uri or type(params) is not dict:
            return []
        from navigation import checked_functions

        if doc.sites is None or doc.outline is None:
            return []
        index = Index(doc.source, encoding)
        source_hash = digest(doc.source)
        funcs = checked_functions(doc.source, index, doc.sites, doc.outline)
        calls = doc.sites["calls"]
        if method in (
            "textDocument/documentHighlight",
            "textDocument/prepareCallHierarchy",
        ):
            if (
                type(params.get("textDocument")) is not dict
                or params["textDocument"].get("uri") != uri
            ):
                return []
            offset = index.offset(params["position"])
            selected = next(
                (
                    f["id"]
                    for f in funcs.values()
                    if f["name_start"] <= offset < f["name_end"]
                ),
                None,
            )
            if selected is None:
                selected = next(
                    (c["target"] for c in calls if c["start"] <= offset < c["end"]),
                    None,
                )
            if selected is None:
                return []
            if method == "textDocument/prepareCallHierarchy":
                return [_item(doc, uri, index, source_hash, funcs[selected])]
            spans = [(funcs[selected]["name_start"], funcs[selected]["name_end"])] + [
                (c["start"], c["end"]) for c in calls if c["target"] == selected
            ]
            return [{"range": index.range(a, b), "kind": 1} for a, b in sorted(spans)]
        if method not in ("callHierarchy/incomingCalls", "callHierarchy/outgoingCalls"):
            return []
        item = params.get("item")
        if type(item) is not dict or type(item.get("data")) is not dict:
            return []
        data = item["data"]
        ident = data.get("id")
        if (
            type(ident) is not str
            or ident not in funcs
            or type(data.get("version")) is not int
            or type(data.get("epoch")) is not int
            or not _same(item, _item(doc, uri, index, source_hash, funcs[ident]))
        ):
            return []
        incoming = method == "callHierarchy/incomingCalls"
        groups = {}
        for c in calls:
            if (c["target"] if incoming else c["caller"]) == ident:
                other = c["caller"] if incoming else c["target"]
                groups.setdefault(other, []).append(index.range(c["start"], c["end"]))
        return [
            (
                {
                    "from": _item(doc, uri, index, source_hash, funcs[other]),
                    "fromRanges": ranges,
                }
                if incoming
                else {
                    "to": _item(doc, uri, index, source_hash, funcs[other]),
                    "fromRanges": ranges,
                }
            )
            for other, ranges in groups.items()
        ]
    except (
        AttributeError,
        ValueError,
        TypeError,
        KeyError,
        UnicodeError,
        RecursionError,
        OverflowError,
    ):
        return []


def search(docs, encoding, params, *, limit=MAX_RESULTS, strict=False):
    """Search supplied open snapshots up to the caller's limit (default 256)."""
    try:
        if (
            type(docs) is not dict
            or type(params) is not dict
            or type(params.get("query")) is not str
            or len(params["query"].encode("utf-8")) > 4096
        ):
            return []
        query = params["query"].casefold()
        found = []
        if any(type(uri) is not str or not uri for uri in docs):
            return []
        for uri in sorted(docs):
            doc = docs[uri]
            if doc.outline is None:
                continue
            index, nodes = _index(doc, encoding)
            for ident, (node, owner) in sorted(
                nodes.items(), key=lambda entry: (entry[1][0]["name_start"], entry[0])
            ):
                if (
                    query not in node["name"].casefold()
                    and query not in ident.casefold()
                ):
                    continue
                symbol = {
                    "name": node["name"],
                    "kind": _KIND[node["kind"]],
                    "location": {
                        "uri": uri,
                        "range": index.range(node["name_start"], node["name_end"]),
                    },
                }
                if owner is not None:
                    symbol["containerName"] = owner
                found.append((uri, node["name_start"], ident, symbol))
                if len(found) == limit:
                    return [entry[3] for entry in found]
        found.sort(key=lambda x: (x[0], x[1], x[2]))
        return [entry[3] for entry in found[:limit]]
    except (
        AttributeError,
        ValueError,
        TypeError,
        KeyError,
        UnicodeError,
        RecursionError,
        OverflowError,
    ):
        if strict:
            raise ValueError("invalid symbol snapshot")
        return []
