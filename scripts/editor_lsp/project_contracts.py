"""Checked project contract headers and exact, source-relative clause positions."""

import re

from projection import digest
from wire import compact, require

_LIMIT = 65536
# The compiler supplies the boundaries. Check the surrounding tokens too,
# so a nested block or a brace inside a comment cannot expose the body.
_MARKERS = re.compile(rb"""//[^\n]*|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|\w+|->|\S""")
_CLAUSES = (b"requires", b"ensures", b"decreases")
_TRIVIA = re.compile(rb"//[^\n]*|\s+")


def _check_boundaries(source, function, end, clauses):
    require(
        source[end : end + 1] == b"{"
        and source[function["end"] - 1 : function["end"]] == b"}"
    )
    depth = 0
    parens = 0
    current = 0
    previous = None
    opened = False
    markers = []
    for token in _MARKERS.finditer(source, function["name_end"], function["end"]):
        value = token[0]
        if value.startswith(b"//"):
            continue
        if value == b"(":
            parens += 1
        elif value == b")":
            parens -= 1
            require(parens >= 0)
        elif value == b"{":
            if token.start() == end:
                require(depth == 0 and not parens)
                opened = True
            depth += 1
        elif value == b"}":
            depth -= 1
            require(
                depth >= 0 and (not opened or depth or token.end() == function["end"])
            )
        elif not depth and not parens and value in _CLAUSES:
            # These words can also name parameters, types and operands.
            # Do not discard all markers inside reported spans. A forged
            # span could otherwise silently absorb the next clause.
            pos = token.start()
            while current < len(clauses) and pos >= clauses[current][1]:
                current += 1
            operand = current < len(clauses) and (
                pos == clauses[current][0]
                or (
                    pos > clauses[current][0]
                    and previous
                    and previous in b"=!+-*/%&|^.~:,<>"
                )
            )
            if not operand and previous != b"->":
                markers.append((pos, token.end(), value.decode()))
        previous = value
    # A `decreases` clause ends the one before it but has no row of its own.
    ends = [start for start, _, word in markers if word == "decreases"]
    markers = [marker for marker in markers if marker[2] != "decreases"]
    require(opened and depth == 0 and not parens and len(markers) == len(clauses))
    for i, (start, stop, phase, _) in enumerate(clauses):
        _, keyword_end, word = markers[i]
        before_next = markers[i + 1][0] if i + 1 < len(markers) else end
        before_next = min([before_next, *(e for e in ends if e > keyword_end)])
        require(phase == word and keyword_end <= start < stop <= before_next)
        left = _TRIVIA.sub(b"", source[keyword_end:start])
        right = _TRIVIA.sub(b"", source[stop:before_next])
        require(left == b"(" * len(left) and right == b")" * len(left))


def validate(sources, functions, rows):
    """Only accept a complete parallel inventory for this exact snapshot."""
    require(type(rows) is list and len(rows) == len(functions))
    buffers = list(sources.values())
    result = {}
    for fn, row in zip(functions, rows, strict=True):
        require(
            type(row) is dict
            and set(row) == {"doc", "id", "header_end", "requires", "ensures"}
        )
        require(
            type(row["doc"]) is int
            and row["doc"] == fn["doc"]
            and row["id"] == fn["id"]
        )
        source = buffers[fn["doc"]]
        end = row["header_end"]
        require(type(end) is int and fn["name_end"] < end < fn["end"])
        clauses = []
        for phase in ("requires", "ensures"):
            require(type(row[phase]) is list)
            previous = fn["name_end"]
            for ordinal, span in enumerate(row[phase]):
                require(type(span) is list and len(span) == 2)
                a, b = span
                require(type(a) is int and type(b) is int and previous <= a < b <= end)
                require(
                    source[a:b].decode().strip()
                    and source[a - 1 : a + 1] != b"\r\n"
                    and source[b - 1 : b + 1] != b"\r\n"
                )
                clauses.append((a, b, phase, ordinal))
                previous = b
        # The language permits interleaving. Keep each phase's ordinal
        # even when presenting clauses in their authored order.
        clauses.sort()
        require(all(a[1] <= b[0] for a, b in zip(clauses, clauses[1:])))
        _check_boundaries(source, fn, end, clauses)
        result[fn["id"]] = (end, tuple(clauses))
    return result


def bounded(result):
    """Apply the same byte limit before and after negotiated hover rendering."""
    return result if len(compact(result)) <= _LIMIT else None


def answer(snapshot, docs, encoding, uri, method, params):
    if snapshot.status != "verified" or not snapshot.agrees(docs):
        return None
    site = snapshot.select(uri, encoding, params.get("position"))
    if not site:
        return None
    target = site["target"]
    decl = snapshot.declarations[target]
    owner = decl["uri"]
    source = snapshot.sources[owner]
    start = decl["full_start"]
    end, clauses = snapshot.contracts[target]
    if end - start > _LIMIT:
        return None
    header = source[start:end].decode()
    if method == "textDocument/hover":
        value = f"{header.rstrip()}\n\n{target}\nProject checked. Proof not requested."
        result = {
            "contents": {"kind": "plaintext", "value": value},
            "range": snapshot.location(site, encoding)["range"],
        }
    else:
        require(method == "semaprax/contract")
        index = snapshot.index(owner, encoding)
        result = {
            "schema": "semaprax.editor-contract.v1",
            "target": target,
            "project_revision": snapshot.revision,
            "source_sha256": digest(source),
            "declaration": snapshot.location(decl, encoding),
            "header": {"text": header, "range": index.range(start, end)},
            "clauses": [
                {
                    "phase": phase,
                    "ordinal": ordinal,
                    "range": index.range(a, b),
                    "text": source[a:b].decode(),
                }
                for a, b, phase, ordinal in clauses
            ],
            "status": "project_checked",
            "proof": "not_requested",
        }
    return bounded(result)
