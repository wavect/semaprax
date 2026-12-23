"""Short complete list for a client retaining the same open UTF-8 bytes."""

from session import obj, reply, failure, uri_of, version_of
from wire import compact, require

_LABELS = {
    "SPX-LINT001": "discarded value",
    "SPX-LINT002": "underscore read",
    "SPX-LINT003": "unused local",
    "SPX-LINT004": "unused parameter",
    "SPX-LINT005": "contract only",
    "SPX-LINT006": "never reassigned",
    "SPX-LINT007": "no contracts",
    "SPX-LINT008": "no ensures",
    "SPX-LINT010": "environment output",
    "SPX-LINT011": "repeated copy",
    "SPX-LINT012": "vacuous contract",
    "SPX-LINT013": "input destination",
    "SPX-LINT014": "unread value",
    "SPX-LINT015": "unreachable arm",
    "SPX-LINT016": "constant condition",
    "SPX-LINT017": "empty contract",
    "SPX-LINT018": "endless repetition",
    "SPX-LINT019": "unneeded effect",
    "SPX-LINT020": "refused argument",
    "SPX-LINT021": "lost or repeated code",
}


def answer(server, ident, params):
    require("textDocument" in params and params.keys() <= {"textDocument", "maxBytes"})
    item = obj(params["textDocument"])
    require(set(item) == {"uri", "version"})
    uri, version = uri_of(item), version_of(item)
    budget = params.get("maxBytes", 16384)
    require(type(budget) is int and 1 <= budget <= 65536)
    doc = server.docs.get(uri)
    if doc is None or doc.blocked or version != doc.version:
        return failure(ident, -32801, "Current document required")
    if doc.review is None:
        return failure(ident, -32803, "No checked review")
    report = doc.review
    items = []
    for f in report["findings"]:
        label = (
            f["subject"] + " true" if f["code"] == "SPX-LINT009" else _LABELS[f["code"]]
        )
        items.append([f["start"], f["end"], label])
    result = dict(
        version=version,
        compilerWarnings=report["compiler_warnings"],
        incomplete=sum(
            not f["persistent"] or f["skipped"] is not None for f in report["functions"]
        ),
        items=items,
    )
    if len(compact(result)) > budget:
        return failure(ident, -32803, "Lint listing exceeds maxBytes")
    return reply(ident, result)
