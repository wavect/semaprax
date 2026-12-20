"""One explicitly configured, ordered group of in-memory source buffers."""

import modules
from wire import require


class Group:
    def __init__(self, members, uri_of):
        require(type(members) is list and 2 <= len(members) <= 16)
        self.members = tuple(uri_of({"uri": u}) for u in members)
        require(len(set(self.members)) == len(self.members))
        self.snapshot = None
        self.projection = None

    def refresh(self, docs, worker):
        live = {u: docs[u] for u in self.members if u in docs}
        snapshot = tuple((u, d.epoch, d.version, d.blocked) for u, d in live.items())
        if self.snapshot == snapshot:
            return []
        self.projection = None
        self.snapshot = snapshot
        pending = len(live) != len(self.members) or any(
            d.blocked for d in live.values()
        )
        if not pending:
            sources = [d.source for d in live.values()]
            if sum(map(len, sources)) <= modules.MAX_SOURCE:
                self.projection = worker.modules(sources)
        diagnostics = []
        if self.projection is None:
            zero = dict(line=0, character=0)
            diagnostics.append(
                dict(
                    range=dict(start=zero, end=zero),
                    source="semaprax",
                    severity=3 if pending else 1,
                    code="modules-incomplete" if pending else "modules-unavailable",
                    message=(
                        "Waiting for all configured module buffers to be open and synchronized."
                        if pending
                        else "The module group failed verification or exceeds the supported editor profile."
                    ),
                )
            )
        updates = []
        for uri, doc in live.items():
            publication = dict(
                jsonrpc="2.0",
                method="textDocument/publishDiagnostics",
                params=dict(uri=uri, version=doc.version, diagnostics=diagnostics),
            )
            if doc.publication != publication:
                doc.publication = publication
                updates.append(publication)
        return updates

    def answer(self, docs, encoding, uri, method, params, hierarchical=False):
        live = {u: docs[u] for u in self.members if u in docs and not docs[u].blocked}
        return modules.answer(
            live,
            self.projection if len(live) == len(self.members) else None,
            encoding,
            uri,
            method,
            params,
            hierarchical=hierarchical,
        )
