"""Page the validated lint inventory of a single synchronized editor buffer."""

from collections import Counter
import hashlib
import re

from positions import Index
from session import failure, obj, reply, uri_of, version_of
from wire import compact, require

_FIELDS = {"textDocument", "function", "code", "limit", "maxBytes", "cursor"}
_RULES = {f"SPX-LINT{i:03}" for i in (*range(1, 13), *range(14, 22))}


def _cursor(binding, offset):
    # A continuation is only a position in an existing read-only view. Keep
    # the offset in the digest so changing its decimal prefix invalidates it.
    key = hashlib.sha256(compact([binding, offset])).hexdigest()
    return f"{offset}.{key}"


def answer(server, ident, params):
    try:
        return _answer(server, ident, obj(params))
    except ValueError:
        return failure(ident, -32602, "Invalid lint review parameters")


def _answer(server, ident, params):
    require(params.keys() <= _FIELDS)
    target = obj(params.get("textDocument"))
    require(set(target) == {"uri", "version"})
    uri, version = uri_of(target), version_of(target)
    limit, budget = params.get("limit", 16), params.get("maxBytes", 4096)
    require(type(limit) is int and 1 <= limit <= 64)
    require(type(budget) is int and 1 <= budget <= 1 << 20)
    code, function = params.get("code"), params.get("function")
    if "code" in params:
        require(type(code) is str and code in _RULES)
    if "function" in params:
        require(type(function) is str and function)
    cursor = params.get("cursor")
    if "cursor" in params:
        require(
            type(cursor) is str
            and re.fullmatch(r"[1-9][0-9]{0,2}\.[a-f0-9]{64}", cursor)
        )

    doc = server.docs.get(uri)
    if doc is None or doc.blocked or doc.version != version:
        return failure(ident, -32801, "Content modified")
    review = doc.review
    if review is None:
        return failure(ident, -32803, "Checked lint review unavailable")

    binding = [
        server.lint_nonce,
        uri,
        doc.epoch,
        version,
        review["source"],
        server.encoding,
        function,
        code,
    ]
    offset = 0
    if cursor:
        offset = int(cursor.split(".", 1)[0])
        if cursor != _cursor(binding, offset):
            return failure(ident, -32801, "Stale lint cursor")

    functions = review["functions"]
    if function:
        require(any(f["id"] == function and f["persistent"] for f in functions))
    selected = [
        f
        for f in review["findings"]
        if (function is None or f["function"] == function)
        and (code is None or f["code"] == code)
    ]
    require(not offset or offset < len(selected))
    result = dict(
        version=version,
        source=review["source"],
        complete=review["complete"],
        incomplete=sum(
            not f["persistent"] or f["skipped"] is not None for f in functions
        ),
        compilerWarnings=review["compiler_warnings"],
        total=review["total"],
        matched=len(selected),
        counts=dict(sorted(Counter(f["code"] for f in selected).items())),
        items=[],
        nextCursor=None,
    )
    # Charge the compact empty envelope once. Each row adds its UTF-8 bytes
    # and possibly a comma. A continuation replaces the four bytes of null.
    size = len(compact(result))
    if size > budget:
        return failure(ident, -32803, "Lint review exceeds maxBytes")
    if not selected:
        return reply(ident, result)

    index = Index(doc.source, server.encoding)
    for i in range(offset, min(offset + limit, len(selected))):
        f = selected[i]
        item = dict(
            function=f["function"],
            code=f["code"],
            subject=f["subject"],
            range=index.range(f["start"], f["end"]),
        )
        more = _cursor(binding, i + 1) if i + 1 < len(selected) else None
        size += len(compact(item)) + int(i > offset)
        if size + len(compact(more)) - 4 > budget:
            break
        result["items"].append(item)
        result["nextCursor"] = more
    if not result["items"]:
        return failure(ident, -32803, "Next lint finding exceeds maxBytes")
    return reply(ident, result)
