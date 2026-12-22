"""Checked completion at existing direct call identifiers in an open module group."""

import subprocess

import module_rename
import module_signatures
import modules
from projection import digest
from wire import compact

# Bound both compiler rechecks and aggregate candidate work per request.
MAX_REVIEWS = 16
MAX_VISIBLE = 4096


def _shape(signature):
    if type(signature) is not tuple or len(signature) != 2:
        return None
    args, result = signature
    if (
        type(args) is not list
        or type(result) is not str
        or not result
        or any(
            type(arg) is not tuple
            or len(arg) != 2
            or type(arg[0]) is not str
            or type(arg[1]) is not str
            or not arg[1]
            for arg in args
        )
    ):
        return None
    return tuple(arg[1] for arg in args), result


def visible_names(report, doc):
    """Return local declarations and imported aliases in completion order."""
    visible = [(f["name"], f["id"]) for f in report["functions"] if f["doc"] == doc]
    visible += [(r["name"], r["target"]) for r in report["imports"] if r["doc"] == doc]
    if len(visible) > MAX_VISIBLE:
        return []
    return sorted(visible)


def alternatives(report, doc, call, signatures):
    """Choose a bounded, deterministic subset before any compiler requests."""
    current = _shape(signatures.get(call["target"]))
    if current is None:
        return []
    return [
        (name, ident)
        for name, ident in visible_names(report, doc)
        if ident != call["target"]
        and name != call["name"]
        and _shape(signatures.get(ident)) == current
    ][:MAX_REVIEWS]


def replacement(sources, report, call, name, ident, *, wide=False):
    """Predict all shifted spans, changing only the selected call's target."""
    edits = [(call["doc"], call["start"], call["end"], name)]
    candidates, expected = module_rename._candidate(
        sources, report, edits, wide_project=wide
    )
    target = next(
        row
        for row in expected["calls"]
        if row["doc"] == call["doc"] and row["start"] == call["start"]
    )
    target["target"] = ident
    return candidates, expected, edits


def answer(docs, report, encoding, uri, method, params, worker):
    try:
        if (
            method != "textDocument/completion"
            or type(params) is not dict
            or type(params.get("textDocument")) is not dict
            or params["textDocument"].get("uri") != uri
        ):
            return []
        uris, sources, stamp, indexes = module_rename._snapshot(docs, report, encoding)
        if uri not in uris or any(
            getattr(doc, "blocked", False) for doc in docs.values()
        ):
            return []
        doc = uris.index(uri)
        offset = indexes[doc].offset(params["position"])
        hits = [
            r
            for r in report["calls"]
            if r["doc"] == doc and r["start"] <= offset <= r["end"]
        ]
        if len(hits) != 1:
            return []
        call = hits[0]
        signatures = module_signatures.signatures(sources, report)
        results = []
        for name, ident in alternatives(report, doc, call, signatures):
            candidates, expected, _ = replacement(sources, report, call, name, ident)
            checked, diagnostics = worker.review(candidates)
            if module_rename._snapshot(docs, report, encoding)[2] != stamp or any(
                getattr(value, "blocked", False) for value in docs.values()
            ):
                return []
            if (
                type(diagnostics) is not list
                or diagnostics
                or not isinstance(checked, modules.Projection)
                or checked.sources != tuple(digest(s) for s in candidates)
                or checked.seal != digest(compact(dict(checked)))
                or not modules._same(dict(checked), expected)
            ):
                continue
            results.append(
                {
                    "label": name,
                    "kind": 3,
                    "detail": ident,
                    "textEdit": {
                        "range": indexes[doc].range(call["start"], call["end"]),
                        "newText": name,
                    },
                }
            )
        if module_rename._snapshot(docs, report, encoding)[2] != stamp or any(
            getattr(value, "blocked", False) for value in docs.values()
        ):
            return []
        return results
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
        return []
