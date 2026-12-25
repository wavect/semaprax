"""Function relations over one reauthenticated project editor response."""

from projection import digest
from relations import MAX_RESULTS, _same
from wire import compact, require


def generation(snapshot, docs):
    """Include every open member, even one whose bytes equal the disk copy."""
    return digest(
        compact(
            [
                snapshot.base_revision,
                snapshot.revision,
                snapshot.graph_digest,
                [
                    [uri, docs[uri].epoch, docs[uri].version]
                    for uri in sorted(snapshot.sources)
                    if uri in docs
                ],
            ]
        )
    )


class Stale(ValueError):
    """The supplied hierarchy item no longer identifies this snapshot."""


def answer(
    snapshot, docs, encoding, uri, method, params, *, limit=MAX_RESULTS, strict=False
):
    empty = None if method == "textDocument/hover" else []
    if snapshot.status != "verified" or not snapshot.agrees(docs):
        if strict:
            raise Stale("stale project")
        return empty

    def index(path):
        return snapshot.index(path, encoding)

    def location(site):
        return index(site["uri"]).range(site["start"], site["end"])

    binding = generation(snapshot, docs)

    def item(target):
        decl = snapshot.declarations[target]
        path = decl["uri"]
        return dict(
            name=decl["text"],
            kind=decl.get("symbol", 12),
            uri=path,
            range=index(path).range(decl["full_start"], decl["full_end"]),
            selectionRange=location(decl),
            data=dict(project=binding, id=target),
        )

    if method.startswith("textDocument/"):
        site = snapshot.select(uri, encoding, params.get("position"))
        if not site:
            return empty
        target = site["target"]
        if method == "textDocument/prepareCallHierarchy":
            return [item(target)]
        if method == "textDocument/hover":
            name = snapshot.declarations[target]["text"]
            return dict(
                range=location(site),
                contents=dict(kind="plaintext", value=f"fn {name}\n{target}"),
            )
        require(method == "textDocument/documentHighlight")
        return [
            dict(range=location(row), kind=1)
            for row in snapshot.sites
            if row["uri"] == uri and row["target"] == target
        ]

    incoming = method == "callHierarchy/incomingCalls"
    require(incoming or method == "callHierarchy/outgoingCalls")
    received = params.get("item")
    if type(received) is not dict or type(received.get("data")) is not dict:
        if strict:
            raise Stale("invalid hierarchy item")
        return []
    target = received["data"].get("id")
    if (
        type(target) is not str
        or target not in snapshot.declarations
        or not _same(received, item(target))
    ):
        if strict:
            raise Stale("stale hierarchy item")
        return []
    groups = {}
    for site in snapshot.sites:
        if site["kind"] != "call":
            continue
        if site["target" if incoming else "caller"] != target:
            continue
        other = site["caller" if incoming else "target"]
        require(site["uri"] == snapshot.declarations[site["caller"]]["uri"])
        groups.setdefault(other, []).append(location(site))
    require(len(groups) <= limit, "hierarchy result limit")
    return [
        {"from" if incoming else "to": item(other), "fromRanges": ranges}
        for other, ranges in sorted(groups.items())
    ]
