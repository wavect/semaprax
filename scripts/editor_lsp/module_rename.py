"""Checked, source-bound rename across an explicit open module group."""

import argparse
from bisect import bisect_right
import copy
from pathlib import Path
import re
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import modules
from positions import Index
from projection import digest
from wire import compact, require

LIMIT = 4 << 20
_NAME = re.compile(r"[a-z_][a-z_0-9]*\Z")
_RESERVED = {
    "main",
    "module",
    "use",
    "function",
    "type",
    "from",
    "as",
    "fn",
    "let",
    "if",
    "else",
    "match",
    "true",
    "false",
    "return",
    "while",
    "loop",
    "break",
    "continue",
    "own",
    "borrow",
    "mut",
    "self",
    "result",
    "requires",
    "ensures",
    "decreases",
    "uses",
    "permit",
    "record",
    "variant",
    "class",
    "resource",
    "interface",
    "protocol",
    "impl",
    "import",
    "effects",
    "failure",
    "const",
    "pub",
}


def _snapshot(docs, report, encoding):
    require(
        type(docs) is dict
        and 2 <= len(docs) <= 16
        and isinstance(report, modules.Projection),
        "invalid group",
    )
    uris = list(docs)
    require(all(type(u) is str and u for u in uris), "invalid URIs")
    values = list(docs.values())
    require(
        all(
            type(d.source) is bytes and type(d.version) is int and type(d.epoch) is int
            for d in values
        ),
        "invalid documents",
    )
    sources = [d.source for d in values]
    stamp = [(u, d.version, d.epoch, digest(d.source)) for u, d in zip(uris, values)]
    require(
        tuple(digest(s) for s in sources) == report.sources
        and digest(compact(dict(report))) == report.seal,
        "stale projection",
    )
    require(
        set(report) == {"functions", "calls", "imports", "references", "indirect"},
        "incomplete inventory",
    )
    return uris, sources, stamp, [Index(s, encoding) for s in sources]


def _selection(report, doc, offset):
    functions = {f["id"]: f for f in report["functions"]}
    for f in report["functions"]:
        if f["doc"] == doc and f["name_start"] <= offset < f["name_end"]:
            return f["id"], None, f["name_start"], f["name_end"]
    for group in ("imports", "calls", "references"):
        for row in report[group]:
            if row["doc"] == doc and row["start"] <= offset < row["end"]:
                target = row["target"]
                f = functions[target]
                alias = (
                    row["name"]
                    if f["doc"] != doc and row["name"] != f["name"]
                    else None
                )
                return target, alias, row["start"], row["end"]
    return None


class BindingCollision(ValueError):
    """Preserve the planner's rejection and identify its first occupied name."""

    def __init__(self, kind, row):
        super().__init__(
            "name collision" if kind == "declaration" else "import collision"
        )
        self.kind = kind
        self.row = row


def _plan(report, ident, alias_doc, alias, replacement):
    funcs = {f["id"]: f for f in report["functions"]}
    require(ident in funcs, "unknown function")
    f = funcs[ident]
    old = alias if alias is not None else f["name"]
    require(
        type(replacement) is str
        and len(replacement.encode()) <= 128
        and _NAME.fullmatch(replacement)
        and replacement not in _RESERVED
        and old != replacement
        and f["name"] != "main",
        "invalid rename",
    )
    edits = []

    def add(d, a, b):
        edits.append((d, a, b, replacement))

    if alias is None:
        add(f["doc"], f["name_start"], f["name_end"])
        affected = {f["doc"]}
        for imp in report["imports"]:
            if imp["target"] == ident and imp["name"] == old:
                affected.add(imp["doc"])
                add(imp["doc"], imp["start"], imp["end"])
        for kind in ("calls", "references"):
            for row in report[kind]:
                if (
                    row["target"] == ident
                    and row["doc"] in affected
                    and row["name"] == old
                ):
                    add(row["doc"], row["start"], row["end"])
    else:
        require(
            type(alias_doc) is int
            and any(
                i["doc"] == alias_doc and i["target"] == ident and i["name"] == alias
                for i in report["imports"]
            ),
            "missing alias",
        )
        affected = {alias_doc}
        for imp in report["imports"]:
            if (
                imp["doc"] == alias_doc
                and imp["target"] == ident
                and imp["name"] == alias
            ):
                add(alias_doc, imp["start"], imp["end"])
        for kind in ("calls", "references"):
            for row in report[kind]:
                if (
                    row["doc"] == alias_doc
                    and row["target"] == ident
                    and row["name"] == alias
                ):
                    add(alias_doc, row["start"], row["end"])
    for row in report["functions"]:
        if row["doc"] in affected and row["name"] == replacement and row["id"] != ident:
            raise BindingCollision("declaration", row)
    for imp in report["imports"]:
        if (
            imp["doc"] in affected
            and imp["name"] == replacement
            and imp["target"] != ident
        ):
            raise BindingCollision("import", imp)
    edits.sort()
    require(
        edits
        and len(edits) <= 32768
        and all((a[0], a[2]) <= (b[0], b[1]) for a, b in zip(edits, edits[1:])),
        "overlapping edits",
    )
    return edits


def _candidate(sources, report, edits, *, wide_project=False):
    limit = (2 << 20) if wide_project else modules.MAX_SOURCE
    size = sum(map(len, sources)) + sum(
        len(text.encode()) - (b - a) for _, a, b, text in edits
    )
    require(0 < size <= limit, "candidate limit")
    by_doc = [[] for _ in sources]
    for doc, start, end, text in edits:
        by_doc[doc].append((start, end, text))
    candidates = []
    for source, rows in zip(sources, by_doc):
        pieces, cursor = [], 0
        for a, b, text in rows:
            require(cursor <= a < b <= len(source), "invalid edit span")
            pieces.extend((source[cursor:a], text.encode()))
            cursor = b
        pieces.append(source[cursor:])
        candidates.append(b"".join(pieces))
    require(all(len(s) <= modules.MAX_SOURCE for s in candidates), "member limit")
    require(sum(map(len, candidates)) == size, "candidate limit")
    expected = copy.deepcopy(dict(report))
    endpoints, deltas, replacements = [], [], []
    for rows in by_doc:
        ends, sums, lookup, total = [], [0], {}, 0
        for a, b, text in rows:
            total += len(text.encode()) - (b - a)
            ends.append(b)
            sums.append(total)
            lookup[(a, b)] = text
        endpoints.append(ends)
        deltas.append(sums)
        replacements.append(lookup)

    def shift(doc, pos):
        return pos + deltas[doc][bisect_right(endpoints[doc], pos)]

    for f in expected["functions"]:
        d = f["doc"]
        a, b, ns, ne = f["start"], f["end"], f["name_start"], f["name_end"]
        replacement = replacements[d].get((ns, ne))
        f["start"], f["end"] = shift(d, a), shift(d, b)
        f["name_start"] = shift(d, ns)
        f["name_end"] = f["name_start"] + (
            len(replacement.encode()) if replacement is not None else ne - ns
        )
        if replacement is not None:
            f["name"] = replacement
    for kind in ("imports", "calls", "references", "indirect"):
        for row in expected[kind]:
            d, a, b = row["doc"], row["start"], row["end"]
            replacement = replacements[d].get((a, b))
            row["start"] = shift(d, a)
            row["end"] = row["start"] + (
                len(replacement.encode()) if replacement is not None else b - a
            )
            if replacement is not None:
                row["name"] = replacement
    return candidates, expected


def _review(worker, sources, report, ident, alias_doc, alias, replacement):
    edits = _plan(report, ident, alias_doc, alias, replacement)
    candidates, expected = _candidate(sources, report, edits)
    checked, diagnostics = worker.review(candidates)
    require(
        type(diagnostics) is list
        and not diagnostics
        and isinstance(checked, modules.Projection),
        "candidate check refused",
    )
    require(
        checked.sources == tuple(digest(s) for s in candidates)
        and checked.seal == digest(compact(dict(checked)))
        and modules._same(dict(checked), expected),
        "candidate inventory changed",
    )
    return edits, candidates


def answer(docs, projection, encoding, uri, method, params, worker):
    try:
        if (
            method not in ("textDocument/prepareRename", "textDocument/rename")
            or type(params) is not dict
            or type(params.get("textDocument")) is not dict
            or params["textDocument"].get("uri") != uri
        ):
            return None
        uris, sources, stamp, indexes = _snapshot(docs, projection, encoding)
        if uri not in uris:
            return None
        doc = uris.index(uri)
        hit = _selection(projection, doc, indexes[doc].offset(params["position"]))
        if hit is None:
            return None
        ident, alias, start, end = hit
        target = next(f for f in projection["functions"] if f["id"] == ident)
        if target["name"] == "main":
            return None
        old = alias if alias is not None else target["name"]
        if method == "textDocument/prepareRename":
            return {"range": indexes[doc].range(start, end), "placeholder": old}
        edits, _ = _review(
            worker,
            sources,
            projection,
            ident,
            doc if alias is not None else None,
            alias,
            params.get("newName"),
        )
        require(
            _snapshot(docs, projection, encoding)[2] == stamp,
            "group changed during review",
        )
        changes = []
        for i, u in enumerate(uris):
            rows = [
                {"range": indexes[i].range(a, b), "newText": text}
                for d, a, b, text in edits
                if d == i
            ]
            if rows:
                changes.append(
                    {
                        "textDocument": {"uri": u, "version": docs[u].version},
                        "edits": rows,
                    }
                )
        return {"documentChanges": changes}
    except (
        ValueError,
        KeyError,
        TypeError,
        AttributeError,
        UnicodeError,
        RecursionError,
        OverflowError,
        StopIteration,
        OSError,
        subprocess.SubprocessError,
    ):
        return None


def encode(sources, report, ident, name, max_bytes, worker, *, packed=False):
    require(type(max_bytes) is int and 0 < max_bytes <= LIMIT, "invalid byte limit")
    require(
        isinstance(report, modules.Projection)
        and report.sources == tuple(digest(s) for s in sources)
        and report.seal == digest(compact(dict(report))),
        "stale projection",
    )
    edits, candidates = _review(worker, sources, report, ident, None, None, name)
    if packed:
        from module_context import digest as compact_digest

        def binding(values):
            return compact_digest(compact([s.decode() for s in values]))

        # Every provider edit consumes the same name width. Reuse it and
        # the replacement once, preserving absolute offsets within each slot.
        width = edits[0][2] - edits[0][1]
        grouped = []
        for doc, start, end, text in edits:
            require(end - start == width and text == name, "inconsistent edits")
            if not grouped or grouped[-1][0] != doc:
                grouped.append([doc])
            grouped[-1].append(start)
        payload = [
            "semaprax.rename-offsets.v1",
            binding(sources),
            binding(candidates),
            ident,
            name,
            width,
            grouped,
        ]
    else:
        payload = [
            "semaprax.module-rename.v1",
            [digest(s) for s in sources],
            [digest(s) for s in candidates],
            ident,
            name,
            [list(e) for e in edits],
        ]
    result = compact(payload) + b"\n"
    require(len(result) <= max_bytes, "response limit")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument(
        "--direct-only",
        action="store_true",
        help="require the direct-call modules v1 profile",
    )
    parser.add_argument(
        "--packed",
        action="store_true",
        help="emit ordered-set bindings and grouped byte offsets",
    )
    parser.add_argument("--id", required=True)
    parser.add_argument("--name", required=True)
    parser.add_argument("--max-bytes", required=True, type=int)
    args = parser.parse_args()
    worker = None
    try:
        from module_context import parse, INPUT_LIMIT
        from worker import Worker

        sources, _ = parse(sys.stdin.buffer.read(INPUT_LIMIT + 1))
        worker = Worker(args.compiler, args.scratch)
        worker.direct_only = args.direct_only
        report, diagnostics = worker.review(sources)
        require(
            isinstance(report, modules.Projection)
            and type(diagnostics) is list
            and not diagnostics,
            "original group refused",
        )
        result = encode(
            sources,
            report,
            args.id,
            args.name,
            args.max_bytes,
            worker,
            packed=args.packed,
        )
        worker.close()
        worker = None
        sys.stdout.buffer.write(result)
        return 0
    except (
        ValueError,
        KeyError,
        TypeError,
        AttributeError,
        UnicodeError,
        OSError,
        RecursionError,
        OverflowError,
        subprocess.SubprocessError,
    ) as exc:
        if worker is not None:
            worker.abort()
        print(f"Module rename unavailable: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
