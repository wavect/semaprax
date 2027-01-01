"""Scalar signature hints over checked module groups and manifest projects."""

from bisect import bisect_right

import modules
from module_rename import _snapshot
from projection import digest
from wire import compact

_SCALARS = {b"i64", b"i32", b"u8", b"usize", b"char", b"f32", b"f64", b"bool"}
MAX_TOKENS = 262144
MAX_HINTS = 4096


def _bound(sources, report):
    if (
        type(sources) is not list
        or not 2 <= len(sources) <= 16
        or any(type(s) is not bytes for s in sources)
        or sum(map(len, sources)) > 262144
        or not isinstance(report, modules.Projection)
        or report.sources != tuple(digest(s) for s in sources)
        or report.seal != digest(compact(dict(report)))
        or set(report) != {"functions", "calls", "imports", "references", "indirect"}
    ):
        raise ValueError("invalid group snapshot")
    for source in sources:
        source.decode("utf-8")


def _tokens(source):
    """Tokenize enough to isolate delimiters, with literals and // comments opaque."""
    tokens, i, n = [], 0, len(source)
    while i < n:
        c = source[i]
        if c in b" \t\r\n\v\f":
            i += 1
            continue
        if source[i : i + 2] == b"//":
            end = source.find(b"\n", i + 2)
            i = n if end < 0 else end
            continue
        start = i
        if c in (34, 39):
            quote = c
            i += 1
            while i < n and source[i] != quote:
                if source[i] == 92:
                    i += 1
                i += 1
            if i >= n:
                raise ValueError("unterminated literal")
            i += 1
        elif 65 <= c <= 90 or 97 <= c <= 122 or c == 95:
            i += 1
            while i < n and (
                65 <= source[i] <= 90
                or 97 <= source[i] <= 122
                or 48 <= source[i] <= 57
                or source[i] == 95
            ):
                i += 1
        else:
            i += 1
        tokens.append((source[start:i], start, i))
        if len(tokens) > MAX_TOKENS:
            raise ValueError("token limit")
    return tokens


def signatures(sources, report):
    _bound(sources, report)
    return _extract(sources, report["functions"])


def _extract(sources, functions):
    # Both validators order functions by document. Keep only the current
    # provider's tokens in memory, even when the project selected --wide.
    current = None
    result = {}
    for f in functions:
        if current != f["doc"]:
            current = f["doc"]
            rows = _tokens(sources[current])
            starts = {t[1]: i for i, t in enumerate(rows)}
        i = starts.get(f["name_start"])
        if i is None or rows[i][0] != f["name"].encode() or rows[i][2] != f["name_end"]:
            raise ValueError("invalid function name")
        i += 1
        if i >= len(rows) or rows[i][0] != b"(":
            continue
        i += 1
        params = []
        try:
            while rows[i][0] != b")":
                name, colon, ty = rows[i][0], rows[i + 1][0], rows[i + 2][0]
                if (
                    not name
                    or not (name[0:1].isalpha() or name[0:1] == b"_")
                    or not all(bytes([x]).isalnum() or x == 95 for x in name)
                    or len(name) > 128
                    or colon != b":"
                    or ty not in _SCALARS
                ):
                    raise ValueError("unsupported parameter")
                params.append((name.decode(), ty.decode()))
                i += 3
                if rows[i][0] == b",":
                    i += 1
                    if rows[i][0] == b")":
                        break
                elif rows[i][0] != b")":
                    raise ValueError("unsupported parameter")
            if (
                rows[i + 1][0] != b"-"
                or rows[i + 2][0] != b">"
                or rows[i + 3][0] not in _SCALARS
            ):
                continue
            if rows[i + 3][2] > f["end"]:
                continue
            result[f["id"]] = (params, rows[i + 3][0].decode())
        except (IndexError, ValueError):
            continue
    return result


def inspect_calls(sources, report, docs):
    sig = signatures(sources, report)
    return sig, {doc: _sites(sources, report, doc, sig) for doc in docs}


def _sites(sources, report, doc, signatures_dict):
    if (
        type(doc) is not int
        or not 0 <= doc < len(sources)
        or type(signatures_dict) is not dict
    ):
        raise ValueError("invalid site request")
    source = sources[doc]
    tokens = _tokens(source)
    by_start = {t[1]: i for i, t in enumerate(tokens)}
    stack, pairs, commas = [], {}, {}
    # Prefix counts allow constant-time refusal of angle-bracket ambiguity.
    angles = [0]
    for i, (token, _, _) in enumerate(tokens):
        angles.append(angles[-1] + int(token in (b"<", b">")))
        if token in (b"(", b"[", b"{"):
            stack.append(i)
            commas[i] = []
            if len(stack) > 1024:
                raise ValueError("nesting limit")
        elif token in (b")", b"]", b"}"):
            if (
                not stack
                or {b")": b"(", b"]": b"[", b"}": b"{"}[token] != tokens[stack[-1]][0]
            ):
                raise ValueError("unbalanced source")
            pairs[stack.pop()] = i
        elif token == b"," and stack:
            commas[stack[-1]].append(i)
    if stack:
        raise ValueError("unbalanced source")
    out = []
    # Keep unsupported nested calls as barriers. Never answer an inner
    # query with the outer signature merely because its own type is complex.
    for ordinal, row in enumerate(report["calls"] + report.get("indirect", [])):
        if row["doc"] != doc:
            continue
        i = by_start.get(row["start"])
        if (
            i is None
            or tokens[i][2] != row["end"]
            or tokens[i][0] != row["name"].encode()
        ):
            raise ValueError("invalid call token")
        op = i + 1
        if op >= len(tokens) or tokens[op][0] != b"(" or op not in pairs:
            continue
        close = pairs[op]
        barrier = (row, tokens[op][1], tokens[close][1], None, None)
        if (
            angles[close] != angles[op + 1]
            # An indirect row has a target list and no single signature.
            or ordinal >= len(report["calls"])
            or row["target"] not in signatures_dict
        ):
            out.append(barrier)
            continue
        separators = commas[op]
        boundaries = [op] + separators
        args = []
        for left in boundaries:
            j = left + 1
            if j < close:
                args.append(tokens[j][1])
        # Never guess at malformed/partial calls or a mismatched checked signature.
        expected = len(signatures_dict[row["target"]][0])
        if len(args) != expected or (separators and separators[-1] + 1 == close):
            out.append(barrier)
            continue
        out.append(
            (
                row,
                tokens[op][1],
                tokens[close][1],
                args,
                [tokens[j][1] for j in separators],
            )
        )
    if "indirect" not in report:
        # A project indexes direct function calls only. A nested builtin
        # can have parentheses without a provider. Don't offer the enclosing
        # function's signature while the cursor is inside such a call.
        covered = {site[1] for site in out}
        for op, close in pairs.items():
            token, start, _ = tokens[op]
            if op and token == b"(" and start not in covered:
                previous = tokens[op - 1][0]
                if previous[:1].isalpha() or previous.startswith(b"_"):
                    out.append((None, start, tokens[close][1], None, None))
    return out


def locate(sites_list, byte_offset):
    if type(sites_list) is not list or type(byte_offset) is not int or byte_offset < 0:
        return None
    matching = [site for site in sites_list if site[1] <= byte_offset <= site[2]]
    if not matching:
        return None
    site = max(matching, key=lambda x: (x[1], -x[2]))
    if site[3] is None:
        return None
    return site, (
        min(bisect_right(site[4], byte_offset), len(site[3]) - 1) if site[3] else None
    )


def _project_calls(project, docs, report, encoding, uri):
    # Project snapshots already authenticated every member and checked the
    # direct projection. Preserve its distinct schema and exact source seal.
    sources = list(project.sources.values())
    if (
        project.status != "verified"
        or not project.agrees(docs)
        or report is not project.projection
        or not isinstance(report, modules.Projection)
        or set(report) != {"functions", "imports", "calls"}
        or report.sources != tuple(digest(s) for s in sources)
        or report.seal != digest(compact(dict(report)))
    ):
        raise ValueError("invalid project snapshot")
    doc = list(project.sources).index(uri)
    needed = {r["target"] for r in report["calls"] if r["doc"] == doc}
    sig = _extract(sources, (f for f in report["functions"] if f["id"] in needed))
    return project.index(uri, encoding), sig, _sites(sources, report, doc, sig)


def signature_help(row, signature, active):
    params_sig, result = signature
    labels = [f"{name}: {ty}" for name, ty in params_sig]
    display = {
        "label": f"{row['name']}({', '.join(labels)}) -> {result}",
        "documentation": row["target"],
        "parameters": [{"label": label} for label in labels],
    }
    value = {"signatures": [display], "activeSignature": 0}
    if active is not None:
        value["activeParameter"] = active
    return value


def answer(docs, report, encoding, uri, method, params, *, project=None):
    empty = [] if method == "textDocument/inlayHint" else None
    try:
        if (
            method not in ("textDocument/signatureHelp", "textDocument/inlayHint")
            or type(params) is not dict
            or type(params.get("textDocument")) is not dict
            or params["textDocument"].get("uri") != uri
        ):
            return empty
        if project is None:
            uris, sources, _, indexes = _snapshot(docs, report, encoding)
            if uri not in uris:
                return empty
            doc = uris.index(uri)
            index = indexes[doc]
            sig, by_doc = inspect_calls(sources, report, [doc])
            found = by_doc[doc]
        else:
            index, sig, found = _project_calls(project, docs, report, encoding, uri)
        if method == "textDocument/signatureHelp":
            hit = locate(found, index.offset(params["position"]))
            if hit is None:
                return None
            site, active = hit
            row = site[0]
            return signature_help(row, sig[row["target"]], active)
        span = params["range"]
        if type(span) is not dict or set(span) != {"start", "end"}:
            return []
        a, b = index.offset(span["start"]), index.offset(span["end"])
        if a > b:
            return []
        hints = []
        for site in found:
            if site[3] is None:
                continue
            params_sig, _ = sig[site[0]["target"]]
            for (name, _), start in zip(params_sig, site[3]):
                if a <= start < b:
                    hints.append(
                        {
                            "position": index.position(start),
                            "label": name + ":",
                            "kind": 2,
                            "paddingRight": True,
                        }
                    )
                    if len(hints) > MAX_HINTS:
                        return []
        hints.sort(key=lambda h: (h["position"]["line"], h["position"]["character"]))
        return hints
    except (
        ValueError,
        KeyError,
        TypeError,
        UnicodeError,
        AttributeError,
        IndexError,
        RecursionError,
        OverflowError,
    ):
        return empty
