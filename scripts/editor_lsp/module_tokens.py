"""Group-bound semantic tokens and structural ranges for verified functions."""

import hashlib

import highlighting
import modules
from positions import Index
from projection import digest
from wire import compact

MAX_TOKENS = 106496


def answer(docs, projection, encoding, uri, method, params, fold_limit):
    if (
        type(docs) is not dict
        or not 2 <= len(docs) <= 16
        or uri not in docs
        or not isinstance(projection, modules.Projection)
        or type(params) is not dict
        or type(params.get("textDocument")) is not dict
        or params["textDocument"].get("uri") != uri
        or type(fold_limit) is not int
        or not 0 <= fold_limit <= 4096
    ):
        raise ValueError("invalid group request")
    uris = list(docs)
    values = list(docs.values())
    if (
        any(type(u) is not str or not u for u in uris)
        or any(
            type(d.source) is not bytes
            or type(d.epoch) is not int
            or d.epoch < 0
            or type(d.version) is not int
            or getattr(d, "blocked", False)
            for d in values
        )
        or tuple(digest(d.source) for d in values) != projection.sources
        or digest(compact(dict(projection))) != projection.seal
    ):
        raise ValueError("stale group")
    sources = [d.source for d in values]
    if "references" in projection:
        request = compact({"moduleReview": [s.decode("utf-8") for s in sources]})
        report, _ = modules.validate_review(
            sources,
            request,
            {
                "schema": "semaprax.editor-module-review.v1",
                "request": digest(request),
                "projection": dict(projection),
                "diagnostics": [],
            },
        )
    else:
        request = compact({"modules": [s.decode("utf-8") for s in sources]})
        report = modules.validate(
            sources,
            request,
            {
                "schema": "semaprax.editor-modules.v1",
                "request": digest(request),
                "projection": dict(projection),
            },
        )
    d = uris.index(uri)
    doc = docs[uri]
    index = Index(doc.source, encoding)
    functions = [f for f in report["functions"] if f["doc"] == d]
    if method == "textDocument/foldingRange":
        result, seen = [], set()
        for f in functions:
            start, end = index.position(f["start"]), index.position(f["end"])
            last = end["line"] - (end["character"] == 0)
            pair = (start["line"], last)
            if start["line"] < last and pair not in seen and len(result) < fold_limit:
                seen.add(pair)
                result.append({"startLine": pair[0], "endLine": pair[1]})
        return result
    if method == "textDocument/selectionRange":
        points = params.get("positions")
        if type(points) is not list or len(points) > 256:
            raise ValueError("invalid positions")
        result = []
        for point in points:
            offset = index.offset(point)
            row = next((f for f in functions if f["start"] <= offset < f["end"]), None)
            if row is None:
                result.append({"range": {"start": point, "end": point}})
            else:
                outer = {"range": index.range(row["start"], row["end"])}
                if row["name_start"] <= offset < row["name_end"]:
                    inner = index.range(row["name_start"], row["name_end"])
                    result.append(
                        {"range": inner, "parent": outer}
                        if inner != outer["range"]
                        else outer
                    )
                else:
                    result.append(outer)
        return result
    if method not in (
        "textDocument/semanticTokens/full",
        "textDocument/semanticTokens/full/delta",
        "textDocument/semanticTokens/range",
    ):
        raise ValueError("unsupported group method")
    kind = highlighting.LEGEND["tokenTypes"].index("function")
    items = [(f["name_start"], f["name_end"], 1) for f in functions]
    for key in ("imports", "calls", "references", "indirect"):
        items.extend(
            (r["start"], r["end"], 0) for r in report.get(key, []) if r["doc"] == d
        )
    if len(items) > MAX_TOKENS:
        raise ValueError("token limit")
    ordered = []
    for a, b, modifier in sorted(items):
        start, end = index.position(a), index.position(b)
        if start["line"] != end["line"] or start["character"] >= end["character"]:
            raise ValueError("invalid token")
        ordered.append(
            (
                (a, b),
                (
                    start["line"],
                    start["character"],
                    end["character"] - start["character"],
                    kind,
                    modifier,
                ),
            )
        )
    if method.endswith("/range"):
        span = params.get("range")
        if type(span) is not dict or set(span) != {"start", "end"}:
            raise ValueError("invalid range")
        a, b = index.offset(span["start"]), index.offset(span["end"])
        if a > b:
            raise ValueError("reversed range")
        return {
            "data": highlighting._encode(
                [r for r in ordered if a <= r[0][0] and r[0][1] <= b]
            )
        }
    data = highlighting._encode(ordered)
    peers = digest(
        compact(
            [
                [u, v.version, v.epoch, digest(v.source)]
                for u, v in docs.items()
                if u != uri
            ]
            + [encoding]
        )
    )
    group = compact(
        [[u, v.version, v.epoch, digest(v.source)] for u, v in docs.items()]
        + [encoding, uri]
    )
    result_id = "mt1:" + hashlib.sha256(group).hexdigest()
    current = {"resultId": result_id, "data": data}
    cached = {**current, "peers": peers}
    if method.endswith("/full"):
        doc.tokens = cached
        return current
    previous_id = params.get("previousResultId")
    if type(previous_id) is not str:
        raise ValueError("invalid previousResultId")
    previous = (
        doc.tokens
        if type(doc.tokens) is dict and doc.tokens.get("resultId") == previous_id
        else doc.previous_tokens
    )
    doc.tokens = cached
    if (
        type(previous) is not dict
        or set(previous) != {"resultId", "data", "peers"}
        or previous["resultId"] != previous_id
        or previous["peers"] != peers
        or type(previous["data"]) is not list
        or len(previous["data"]) > MAX_TOKENS * 5
        or len(previous["data"]) % 5
        or any(type(n) is not int or n < 0 for n in previous["data"])
    ):
        return current
    old = previous["data"]
    prefix = 0
    while (
        prefix + 5 <= min(len(old), len(data))
        and old[prefix : prefix + 5] == data[prefix : prefix + 5]
    ):
        prefix += 5
    suffix = 0
    while (
        suffix + 5 <= min(len(old) - prefix, len(data) - prefix)
        and old[len(old) - suffix - 5 : len(old) - suffix]
        == data[len(data) - suffix - 5 : len(data) - suffix]
    ):
        suffix += 5
    if prefix == len(old) == len(data):
        return {"resultId": result_id, "edits": []}
    edit = {"start": prefix, "deleteCount": len(old) - prefix - suffix}
    replacement = data[prefix : len(data) - suffix if suffix else len(data)]
    if replacement:
        edit["data"] = replacement
    return {"resultId": result_id, "edits": [edit]}
