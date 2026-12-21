"""Validated compiler outline projections for standalone LSP navigation."""

from positions import Index
from projection import digest
from wire import decode

_LIMIT = 4 << 20
_FIELDS = {"id", "name", "kind", "start", "end", "name_start", "name_end", "children"}
_KINDS = {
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
_CHILDREN = {
    "record": {"field"},
    "variant": {"case"},
    "class": {"field", "method"},
    "case": {"field"},
    "interface": {"import"},
    "protocol": {"requirement"},
}
_ROOT = set(_KINDS) - {"field", "case", "method", "requirement", "import"}


def load(compiler, scratch, source: bytes) -> list:
    from actions import _resident

    Index(source)
    _resident.regular(compiler)
    if not scratch.is_absolute() or not scratch.is_dir():
        raise ValueError("invalid scratch")
    rc, raw = _resident.invoke(
        [str(compiler), "editor-buffer", "outline"], source, scratch, _LIMIT
    )
    if rc != 0 or not raw.endswith(b"\n") or raw.count(b"\n") != 1:
        raise ValueError("compiler refused outline")
    return validate(source, decode(raw))


def validate(source: bytes, envelope: dict, *, allow_refusal=False) -> list | None:
    index = Index(source)
    if (
        type(envelope) is not dict
        or set(envelope) != {"schema", "operation", "source_sha256", "projection"}
        or envelope["schema"] != "semaprax.editor-buffer.v1"
        or envelope["operation"] != "outline"
        or envelope["source_sha256"] != digest(source)
    ):
        raise ValueError("invalid outline envelope")
    report = envelope["projection"]
    if report is None and allow_refusal:
        return None
    if (
        type(report) is not dict
        or set(report) != {"schema", "declarations"}
        or report["schema"] != "semaprax.outline.v1"
        or type(report["declarations"]) is not list
    ):
        raise ValueError("invalid outline projection")
    identifiers = set()
    count = 0

    def siblings(rows, parent=None, depth=0):
        nonlocal count
        if depth > 32:
            raise ValueError("outline nesting limit")
        previous = -1
        for row in rows:
            count += 1
            if count > 4096 or type(row) is not dict or set(row) != _FIELDS:
                raise ValueError("invalid declaration")
            name, ident, kind = row["name"], row["id"], row["kind"]
            if (
                type(name) is not str
                or not name.isidentifier()
                or len(name.encode("utf-8")) > 128
                or type(ident) is not str
                or not ident
                or len(ident.encode("utf-8")) > 256
                or any(ord(c) < 32 or ord(c) == 127 for c in ident)
                or ident in identifiers
                or type(kind) is not str
                or kind not in _KINDS
                or kind
                not in (
                    _ROOT if parent is None else _CHILDREN.get(parent["kind"], set())
                )
                or type(row["children"]) is not list
            ):
                raise ValueError("invalid declaration identity")
            identifiers.add(ident)
            a, b, na, nb = (row[k] for k in ("start", "end", "name_start", "name_end"))
            if (
                any(type(n) is not int for n in (a, b, na, nb))
                or not 0 <= a <= na < nb <= b <= len(source)
                or a < previous
                or source[na:nb] != name.encode("utf-8")
                or parent is not None
                and not parent["start"] <= a < b <= parent["end"]
            ):
                raise ValueError("invalid declaration span")
            if (
                na
                and (
                    source[na - 1] >= 128
                    or chr(source[na - 1]).isalnum()
                    or source[na - 1] == 95
                )
            ) or (
                nb < len(source)
                and (source[nb] >= 128 or chr(source[nb]).isalnum() or source[nb] == 95)
            ):
                raise ValueError("name is not at identifier boundary")
            index.range(a, b)
            index.range(na, nb)
            if parent and a < parent["name_end"] and b > parent["name_start"]:
                raise ValueError("child overlaps parent name")
            previous = b
            siblings(row["children"], row, depth + 1)

    siblings(report["declarations"])
    return report["declarations"]


def answer(
    rows,
    source: bytes,
    encoding: str,
    uri: str,
    method: str,
    params: dict,
    *,
    hierarchical: bool,
    fold_limit: int,
    fields_only: bool = False,
):
    index = Index(source, encoding)
    if (
        type(uri) is not str
        or not uri
        or type(params) is not dict
        or type(params.get("textDocument")) is not dict
        or params["textDocument"].get("uri") != uri
        or type(hierarchical) is not bool
        or type(fold_limit) is not int
        or not 0 <= fold_limit <= 4096
    ):
        raise ValueError("invalid request")
    ordered = []

    def walk(items, parents):
        for row in items:
            ordered.append((row, parents))
            walk(row["children"], parents + [row])

    walk(rows, [])

    def selection(row):
        return index.range(row["name_start"], row["name_end"])

    def location(row):
        return {"uri": uri, "range": selection(row)}

    def nested(row):
        return {
            "name": row["name"],
            "detail": row["id"],
            "kind": _KINDS[row["kind"]],
            "range": index.range(row["start"], row["end"]),
            "selectionRange": selection(row),
            "children": [nested(c) for c in row["children"]],
        }

    if method == "textDocument/documentSymbol":
        if hierarchical:
            return [nested(row) for row in rows]
        return [
            dict(
                {
                    "name": row["name"],
                    "kind": _KINDS[row["kind"]],
                    "location": location(row),
                },
                **({"containerName": parents[-1]["name"]} if parents else {}),
            )
            for row, parents in ordered
        ]
    if method == "textDocument/foldingRange":
        result, seen = [], set()
        for row, _ in ordered:
            start, end = index.position(row["start"]), index.position(row["end"])
            last = end["line"] - (end["character"] == 0)
            pair = (start["line"], last)
            if start["line"] < last and pair not in seen and len(result) < fold_limit:
                seen.add(pair)
                result.append({"startLine": pair[0], "endLine": pair[1]})
        return result
    if method == "textDocument/selectionRange":
        positions = params.get("positions")
        if type(positions) is not list or len(positions) > 256:
            raise ValueError("invalid positions")
        result = []
        for point in positions:
            offset = index.offset(point)
            matches = [(r, p) for r, p in ordered if r["start"] <= offset < r["end"]]
            if not matches:
                result.append({"range": {"start": point, "end": point}})
                continue
            row, parents = matches[-1]
            ranges = [index.range(r["start"], r["end"]) for r in parents + [row]]
            if row["name_start"] <= offset < row["name_end"]:
                ranges.append(selection(row))
            chain = None
            for span in ranges:
                if chain is None or chain["range"] != span:
                    chain = {"range": span, **({"parent": chain} if chain else {})}
            result.append(chain)
        return result
    if method not in ("textDocument/hover", "textDocument/definition"):
        raise ValueError("unsupported method")
    offset = index.offset(params.get("position"))
    selected = next(
        (
            (row, parents)
            for row, parents in ordered
            if row["name_start"] <= offset < row["name_end"]
        ),
        None,
    )
    if selected is None:
        return None
    row, parents = selected
    if fields_only and row["kind"] != "field":
        return None
    if method == "textDocument/definition":
        return location(row)
    owner = f"\nOwner: {parents[-1]['name']} ({parents[-1]['id']})" if parents else ""
    return {
        "contents": {
            "kind": "plaintext",
            "value": f"{row['kind']} {row['name']}\nIdentity: {row['id']}{owner}",
        },
        "range": selection(row),
    }
