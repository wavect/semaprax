"""Semantic tokens from verified declaration and direct-call inventories."""

import hashlib

from positions import Index, TOKEN_LEGEND as LEGEND

_KIND = {
    "function": "function",
    "method": "method",
    "record": "struct",
    "field": "property",
    "variant": "enum",
    "case": "enumMember",
    "class": "class",
    "resource": "class",
    "interface": "interface",
    "import": "function",
    "protocol": "interface",
    "requirement": "method",
}
MAX_TOKENS = 36864


def token_edits(old, data, sparse):
    """LSP splice coordinates address integers in the original result vector."""
    if old == data:
        return []
    start = 0
    while start < min(len(old), len(data)) and old[start] == data[start]:
        start += 1
    before, after = len(old), len(data)
    while before > start and after > start and old[before - 1] == data[after - 1]:
        before -= 1
        after -= 1
    edit = {"start": start, "deleteCount": before - start}
    if after > start:
        edit["data"] = data[start:after]
    single = [edit]
    if not sparse or before != after or after - start < 26:
        return single

    # Avoid a quadratic diff. Only split aligned replacements, at gaps
    # large enough to pay for another edit object. Bound client replay work.
    edits = []
    last = start
    for i in range(start + 1, after):
        if old[i] == data[i]:
            continue
        if i - last > 24:
            if len(edits) == 63:
                return single
            edits.append(
                dict(
                    start=start,
                    deleteCount=last + 1 - start,
                    data=data[start : last + 1],
                )
            )
            start = i
        last = i
    if not edits:
        return single
    edits.append(dict(start=start, deleteCount=after - start, data=data[start:after]))
    from wire import compact

    return edits if len(compact(edits)) < len(compact(single)) else single


def _build(doc, encoding):
    index = Index(doc.source, encoding)
    if type(doc.epoch) is not int or doc.epoch < 0 or type(doc.version) is not int:
        raise ValueError("invalid snapshot identity")
    found = {}

    def add(start, end, name, kind, modifier):
        if (
            type(start) is not int
            or type(end) is not int
            or type(name) is not str
            or not 0 <= start < end <= len(doc.source)
            or doc.source[start:end] != name.encode("utf-8")
        ):
            raise ValueError("invalid token span")
        a, b = index.position(start), index.position(end)
        if a["line"] != b["line"] or b["character"] <= a["character"]:
            raise ValueError("invalid token range")
        key = (start, end)
        token = (
            a["line"],
            a["character"],
            b["character"] - a["character"],
            LEGEND["tokenTypes"].index(kind),
            modifier,
        )
        if key in found and found[key] != token:
            raise ValueError("conflicting token")
        found[key] = token
        if len(found) > MAX_TOKENS:
            raise ValueError("token limit")

    def declarations(rows, depth=0):
        if type(rows) is not list or depth > 32:
            raise ValueError("invalid outline")
        for row in rows:
            kind = _KIND[row["kind"]]
            add(row["name_start"], row["name_end"], row["name"], kind, 1)
            declarations(row["children"], depth + 1)

    if doc.outline is not None:
        declarations(doc.outline)
    if doc.sites is not None:
        functions = doc.sites["functions"]
        calls = doc.sites["calls"]
        names = {
            row["id"]: (row["name"], "method" if "owner" in row else "function")
            for row in functions
        }
        if doc.outline is None:
            for row in functions:
                add(row["start"], row["end"], *names[row["id"]], 1)
        for row in calls:
            add(row["start"], row["end"], *names[row["target"]], 0)
    ordered = sorted(found.items())
    if any(ordered[i][0][1] > ordered[i + 1][0][0] for i in range(len(ordered) - 1)):
        raise ValueError("overlapping tokens")
    return index, ordered


def _encode(ordered):
    data = []
    last_line = last_char = 0
    for _, (line, character, length, kind, modifiers) in ordered:
        delta_line = line - last_line
        data.extend(
            (
                delta_line,
                character - last_char if delta_line == 0 else character,
                length,
                kind,
                modifiers,
            )
        )
        last_line, last_char = line, character
    return data


def answer(doc, uri: str, encoding: str, method: str, params: dict, *, sparse=False):
    if (
        type(uri) is not str
        or not uri
        or type(params) is not dict
        or type(params.get("textDocument")) is not dict
        or params["textDocument"].get("uri") != uri
    ):
        raise ValueError("invalid request")
    if method not in (
        "textDocument/semanticTokens/full",
        "textDocument/semanticTokens/full/delta",
        "textDocument/semanticTokens/range",
    ):
        raise ValueError("unsupported method")
    index, ordered = _build(doc, encoding)
    if method == "textDocument/semanticTokens/range":
        span = params.get("range")
        if type(span) is not dict or set(span) != {"start", "end"}:
            raise ValueError("invalid range")
        a, b = index.offset(span["start"]), index.offset(span["end"])
        if a > b:
            raise ValueError("reversed range")
        return {
            "data": _encode(
                [item for item in ordered if a <= item[0][0] and item[0][1] <= b]
            )
        }
    data = _encode(ordered)
    binding = (
        str(doc.epoch) + ":" + str(doc.version) + ":" + encoding + ":"
    ).encode() + doc.source
    result_id = "st1:" + hashlib.sha256(binding).hexdigest()
    current = {"resultId": result_id, "data": data}
    if method == "textDocument/semanticTokens/full":
        doc.tokens = current
        return current
    previous_id = params.get("previousResultId")
    if type(previous_id) is not str:
        raise ValueError("invalid previousResultId")
    previous = (
        doc.tokens
        if type(doc.tokens) is dict and doc.tokens.get("resultId") == previous_id
        else doc.previous_tokens
    )
    doc.tokens = current
    if (
        type(previous) is not dict
        or set(previous) != {"resultId", "data"}
        or type(previous["resultId"]) is not str
        or previous["resultId"] != previous_id
        or type(previous["data"]) is not list
        or len(previous["data"]) % 5
        or len(previous["data"]) > MAX_TOKENS * 5
        or any(type(n) is not int or n < 0 for n in previous["data"])
    ):
        return current
    return {"resultId": result_id, "edits": token_edits(previous["data"], data, sparse)}
