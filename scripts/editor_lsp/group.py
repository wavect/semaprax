"""One explicitly configured, ordered group of in-memory source buffers."""

import modules
from positions import Index
from wire import require


class Group:
    def __init__(self, members, uri_of, encoding):
        self.encoding = encoding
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
        issues = []
        if not pending:
            sources = [d.source for d in live.values()]
            if sum(map(len, sources)) <= modules.MAX_SOURCE:
                self.projection, issues = worker.review(sources)
        generic = []
        if self.projection is None:
            zero = dict(line=0, character=0)
            generic.append(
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
        # A document without a primary error still needs to know why its
        # otherwise valid locations became unavailable. Never guess a slot.
        global_issues = [row for row in issues if row["doc"] is None]
        if global_issues:
            row = global_issues[0]
            generic[0]["message"] = f"Module group ({row['code']}) — {row['message']}"
        touched = {uri for uri, doc in live.items() if doc.publication is None}
        updates = []
        for uri, doc in live.items():
            if self.projection is None or touched != {uri}:
                doc.tokens = doc.previous_tokens = None
            diagnostics = []
            index = None
            slot = self.members.index(uri)
            for row in issues:
                if row["doc"] != slot:
                    continue
                if index is None:
                    index = Index(doc.source, self.encoding)
                loc = index.range(row["start"] or 0, row["end"] or 0)
                diagnostics.append(
                    dict(
                        range=loc,
                        source="semaprax",
                        severity=1,
                        code=row["code"],
                        message=row["message"],
                    )
                )
            diagnostics.extend(generic)
            publication = dict(
                jsonrpc="2.0",
                method="textDocument/publishDiagnostics",
                params=dict(uri=uri, version=doc.version, diagnostics=diagnostics),
            )
            if doc.publication != publication:
                doc.publication = publication
                updates.append(publication)
        return updates

    def answer(
        self,
        docs,
        encoding,
        uri,
        method,
        params,
        hierarchical=False,
        *,
        worker=None,
        fold_limit=4096,
        sparse=False,
    ):
        live = {u: docs[u] for u in self.members if u in docs and not docs[u].blocked}
        if self.projection is not None and len(live) == len(self.members):
            if method == "textDocument/completion":
                import module_completion

                return module_completion.answer(
                    live, self.projection, encoding, uri, method, params, worker
                )
            if method in ("textDocument/signatureHelp", "textDocument/inlayHint"):
                import module_signatures

                return module_signatures.answer(
                    live, self.projection, encoding, uri, method, params
                )
            if method in ("textDocument/prepareRename", "textDocument/rename"):
                import module_rename

                return module_rename.answer(
                    live, self.projection, encoding, uri, method, params, worker
                )
            if method.startswith("textDocument/semanticTokens/") or method in (
                "textDocument/foldingRange",
                "textDocument/selectionRange",
            ):
                import module_tokens

                return module_tokens.answer(
                    live,
                    self.projection,
                    encoding,
                    uri,
                    method,
                    params,
                    fold_limit,
                    sparse=sparse,
                )
        return modules.answer(
            live,
            self.projection if len(live) == len(self.members) else None,
            encoding,
            uri,
            method,
            params,
            hierarchical=hierarchical,
        )
