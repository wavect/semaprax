"""Single-connection editor state. All URIs are opaque client identifiers."""

import re

from positions import changes, MAX_SOURCE, TOKEN_LEGEND
from projection import publish, _publish_indexed
from wire import frame, read, require


class Document:
    def __init__(self, source, version, publication, epoch=0, previous_tokens=None):
        self.epoch = epoch
        self.previous_tokens = previous_tokens
        self.tokens = None
        self.sites = None
        self.completion = None
        self.source = source
        self.version = version
        self.publication = publication
        self.review = self.previous_review = self.lint_rows = None
        self.project = False
        self.diagnostic_id = None
        self.blocked = False
        # A document is replaced (never edited in place) on acceptance.
        self.outline = None

    def block(self):
        self.blocked = True
        self.review = self.previous_review = self.lint_rows = None
        self.completion = None
        self.outline = self.sites = self.tokens = self.previous_tokens = None


OUTLINE_METHODS = {
    "textDocument/selectionRange",
    "textDocument/foldingRange",
    "textDocument/documentSymbol",
}
HIERARCHY = {"callHierarchy/incomingCalls", "callHierarchy/outgoingCalls"}
RELATIONS = HIERARCHY | {
    "textDocument/prepareCallHierarchy",
    "textDocument/documentHighlight",
}
TOKENS = {
    "textDocument/semanticTokens/full",
    "textDocument/semanticTokens/full/delta",
    "textDocument/semanticTokens/range",
}
GROUP_LIST = {"textDocument/completion", "textDocument/inlayHint"}
GROUP_ASSISTANCE = GROUP_LIST | {"textDocument/signatureHelp"}
PROJECT_ARGUMENTS = {"textDocument/signatureHelp", "textDocument/inlayHint"}
LIST_METHODS = (
    GROUP_LIST
    | OUTLINE_METHODS
    | RELATIONS
    | {
        "textDocument/references",
        "textDocument/formatting",
        "textDocument/codeAction",
    }
)
READ_METHODS = {"textDocument/definition", "textDocument/hover", "semaprax/contract"}
RENAME_METHODS = {"textDocument/prepareRename", "textDocument/rename"}


def reply(ident, result):
    return dict(jsonrpc="2.0", id=ident, result=result)


def failure(ident, code, message):
    return dict(jsonrpc="2.0", id=ident, error=dict(code=code, message=message))


def obj(value):
    require(type(value) is dict)
    return value


def hover_format(text):
    hover = obj(text.get("hover", {}))
    if "contentFormat" not in hover:
        return "plaintext"
    formats = hover["contentFormat"]
    require(type(formats) is list and all(type(value) is str for value in formats))
    return next(
        (value for value in formats if value in ("plaintext", "markdown")), None
    )


def format_hover(result, kind):
    if result is None or kind is None:
        return None
    if kind == "plaintext":
        return result
    value = result["contents"]["value"]
    # A fence longer than every matching run cannot be closed by source text.
    lengths = [
        max(
            3,
            max((len(run.group()) for run in re.finditer(pattern, value)), default=0)
            + 1,
        )
        for pattern in (r"`+", r"~+")
    ]
    char, length = min(zip(("`", "~"), lengths), key=lambda item: item[1])
    fence = char * length
    return {
        **result,
        "contents": {"kind": "markdown", "value": f"{fence}\n{value}\n{fence}"},
    }


def uri_of(doc):
    value = doc.get("uri")
    require(
        type(value) is str
        and 0 < len(value.encode()) <= 4096
        and ":" in value
        and not any(ord(c) < 32 for c in value)
    )
    return value


def version_of(doc):
    version = doc.get("version")
    require(type(version) is int and -(1 << 31) <= version < (1 << 31))
    return version


def warning():
    return dict(
        jsonrpc="2.0",
        method="window/logMessage",
        params=dict(
            type=2,
            message="SEMAPRAX rejected a buffer notification. Resend the full document at a newer version or reopen it.",
        ),
    )


def clear_diagnostics(uri):
    # No checked version exists for a closed or unsynchronized buffer.
    return dict(
        jsonrpc="2.0",
        method="textDocument/publishDiagnostics",
        params=dict(uri=uri, diagnostics=[]),
    )


class Server:
    def __init__(
        self,
        worker,
        *,
        project=None,
        wide=False,
        resident=False,
        contracts=False,
        lint_review=False,
        resident_lint=False,
        project_process=None,
        parse_advisory=None,
    ):
        self.lint_only = False
        self.lint_nonce = None
        self.resident_lint = resident_lint
        self.parse_advisory = None
        if parse_advisory is not None:
            from parse_advisory import Helper

            self.parse_advisory = Helper(parse_advisory)
        if lint_review or resident_lint:
            require(project is None)
            import secrets

            self.lint_nonce = secrets.token_hex(16)
        self.project_snapshot = None
        self.project = None
        if project is not None:
            from project import Project

            self.project = Project(
                project,
                wide=wide,
                resident=resident,
                contracts=contracts,
                prepared=project_process,
                worker=worker,
            )

        self.worker = worker
        self.docs = {}
        self.epoch = 0
        self.phase = "start"
        self.encoding = "utf-16"
        self.hover_format = "plaintext"
        self.diagnostic_help_hover = False
        self.sparse_tokens = False
        self.fixes = False
        self.closed_file_rename = False
        self.fix_all = False
        self.group = None
        self.pull = None

    def initialize(self, params):
        capabilities = obj(obj(params).get("capabilities", {}))
        encodings = obj(capabilities.get("general", {})).get("positionEncodings", [])
        require(type(encodings) is list and all(type(e) is str for e in encodings))
        edit = obj(obj(capabilities.get("workspace", {})).get("workspaceEdit", {}))
        text = obj(capabilities.get("textDocument", {}))
        hover_kind = hover_format(text)
        rename = obj(text.get("rename", {}))
        symbols = obj(text.get("documentSymbol", {}))
        hierarchical = symbols.get("hierarchicalDocumentSymbolSupport") is True
        limit = obj(text.get("foldingRange", {})).get("rangeLimit", 4096)
        require(type(limit) is int and limit >= 0)
        fold_limit = min(limit, 4096)
        fixes = edit.get("documentChanges") is True
        rename_cap = fixes
        if fixes and rename.get("prepareSupport") is True:
            rename_cap = dict(prepareProvider=True)
        encoding = next(
            (e for e in encodings if e in ("utf-16", "utf-8", "utf-32")), "utf-16"
        )
        options = params.get("initializationOptions")
        sparse = fix_all = direct_only = False
        diagnostic_help_hover = False
        group = diagnostics = None
        if type(options) is dict:
            sparse = options.get("semapraxSparseTokenEdits", False)
            require(type(sparse) is bool)
            diagnostic_help_hover = options.get("semapraxDiagnosticHelpHover", False)
            require(type(diagnostic_help_hover) is bool)
        closed_file_rename = False
        if type(options) is dict and "semaprax" in options:
            semaprax = obj(options["semaprax"])
            closed_file_rename = semaprax.get("closedFileRename", False)
            require(type(closed_file_rename) is bool)
        compact = lint_only = False
        if type(options) is dict and "semapraxDiagnosticProfile" in options:
            profile = options["semapraxDiagnosticProfile"]
            require(profile in ("full", "compact", "lint") and "diagnostic" in text)
            lint_only = profile == "lint"
            require(not lint_only or (self.lint_nonce and not fixes))
            compact = profile == "compact"
            require(not (compact and fixes))
        if type(options) is dict and "semapraxModules" in options:
            require(self.project is None and self.lint_nonce is None)
            from group import Group

            profile = options.get("semapraxModuleProfile", "direct")
            require(profile in ("direct", "review"))
            group = Group(options["semapraxModules"], uri_of, encoding)
            direct_only = profile == "direct"
        assistance = dict(
            signatureHelpProvider=dict(triggerCharacters=["(", ","]),
            completionProvider=dict(resolveProvider=False),
        )
        if self.lint_nonce:
            assistance["experimental"] = {
                "semapraxLintReviewProvider": True,
                "semapraxLintLinesProvider": True,
                "semapraxLintDeltaProvider": True,
            }
        if self.project and self.project.contracts:
            assistance["experimental"] = {"semapraxContractProvider": True}
        if group or self.project:
            assistance["inlayHintProvider"] = True
        if "diagnostic" in text:
            obj(text["diagnostic"])
            import pull

            diagnostics = pull.Diagnostics(
                obj(capabilities.get("workspace", {}).get("diagnostics", {})).get(
                    "refreshSupport"
                )
                is True,
                compact,
            )
            assistance["diagnosticProvider"] = dict(
                interFileDependencies=bool(group or self.project),
                workspaceDiagnostics=True,
            )
        provider = fixes
        if fixes and group is None and self.project is None:
            import actions

            fix_all = actions.supports_fix_all(text)
            if fix_all:
                provider = dict(codeActionKinds=["quickfix", actions.FIX_ALL])

        # Invalid initialization is retryable. Commit only after every
        # capability, module selector and diagnostic profile has validated.
        self.hover_format = hover_kind
        self.diagnostic_help_hover = diagnostic_help_hover
        self.hierarchical = hierarchical
        self.fold_limit = fold_limit
        self.fixes = fixes
        self.closed_file_rename = closed_file_rename
        self.fix_all = fix_all
        self.encoding = encoding
        self.sparse_tokens = sparse
        self.group = group
        self.pull = diagnostics
        if group is not None:
            self.worker.direct_only = direct_only
        self.phase = "starting"
        self.lint_only = lint_only
        if lint_only:
            return dict(
                capabilities=dict(
                    positionEncoding=self.encoding,
                    textDocumentSync=dict(
                        openClose=True, change=2, save=dict(includeText=False)
                    ),
                    diagnosticProvider=assistance["diagnosticProvider"],
                    experimental=assistance["experimental"],
                )
            )
        return dict(
            capabilities=dict(
                positionEncoding=self.encoding,
                textDocumentSync=dict(
                    openClose=True, change=2, save=dict(includeText=False)
                ),
                codeActionProvider=provider,
                renameProvider=rename_cap,
                documentSymbolProvider=True,
                selectionRangeProvider=True,
                documentHighlightProvider=True,
                callHierarchyProvider=True,
                workspaceSymbolProvider=True,
                semanticTokensProvider=dict(
                    legend=TOKEN_LEGEND, range=True, full=dict(delta=True)
                ),
                foldingRangeProvider=True,
                definitionProvider=True,
                hoverProvider=hover_kind is not None,
                documentFormattingProvider=True,
                referencesProvider=True,
                **assistance,
            ),
            serverInfo=dict(name="semaprax-standalone"),
        )

    def rejection(self):
        packets = [warning()]
        if self.project:
            return [*packets, *self.project.refresh(self)]
        if self.group:
            packets.extend(self.group.refresh(self.docs, self.worker))
        # A standalone publication survives only until the first rejection
        # that blocks its buffer. Further relative edits still warn.
        for uri, doc in self.docs.items():
            if self.group and uri in self.group.members:
                continue
            if doc.blocked and doc.publication is not None:
                doc.publication = None
                if not self.pull:
                    packets.append(clear_diagnostics(uri))
        return packets

    def sync(self, method, params):
        identifier = obj(obj(params).get("textDocument"))
        uri = uri_of(identifier)
        doc = self.docs.get(uri)
        member = self.group is not None and uri in self.group.members
        previous_tokens = None
        baseline = cached_rows = None
        if method == "textDocument/didClose":
            require(doc is not None)
            del self.docs[uri]
            clear = clear_diagnostics(uri)
            if self.project:
                return [clear, *self.project.refresh(self)]
            return (
                [clear, *self.group.refresh(self.docs, self.worker)]
                if member
                else clear
            )
        if method == "textDocument/didSave":
            require(doc is not None and not doc.blocked)
            if "text" in params and params["text"] != doc.source.decode():
                doc.block()
                return self.rejection()
            return self.project.refresh(self) if self.project else None
        if method == "textDocument/didOpen":
            require(doc is None and len(self.docs) < 16)
            version = version_of(identifier)
            text = identifier.get("text")
            require(type(text) is str)
            candidate = text.encode()
        else:
            require(doc is not None)
            try:
                version = version_of(identifier)
            except ValueError:
                doc.block()
                raise
            if version <= doc.version:
                return None
            # A dropped update invalidates subsequent relative positions. Only
            # a newer complete snapshot or close/open can restore the chain.
            edits = params.get("contentChanges")
            resync = doc.blocked
            if doc.review is not None and not resync:
                baseline = (doc.version, doc.review)
                cached_rows = doc.lint_rows
            previous_tokens = doc.tokens
            doc.block()
            doc.version = version
            require(type(edits) is list and edits)
            if resync:
                require(type(edits[0]) is dict and set(edits[0]) == {"text"})
            candidate = changes(doc.source, edits, self.encoding)
        require(len(candidate) <= MAX_SOURCE)
        if member or self.project:
            self.epoch += 1
            self.docs[uri] = Document(
                candidate, version, None, self.epoch, previous_tokens
            )
            if self.project:
                return self.project.refresh(self)
            return self.group.refresh(self.docs, self.worker)
        reusable = baseline is not None and candidate == doc.source
        review = None
        additional = []
        index = None
        if self.resident_lint and not reusable:
            (rows, review, additional), index = self.worker._check_review_indexed(
                candidate
            )
        else:
            rows = self.worker.check(candidate)
            if self.lint_nonce and not any(row["severity"] == "error" for row in rows):
                if reusable:
                    review, additional = baseline[1], cached_rows
                else:
                    from lint_support import lint_evidence

                    review, additional = lint_evidence.analyze(
                        self.worker.compiler, self.worker.scratch, candidate
                    )
        original = len(rows)
        if (
            self.parse_advisory
            and review is None
            and any(r["severity"] == "error" for r in rows)
        ):
            import parse_advisory
            import subprocess

            try:
                additional.extend(
                    parse_advisory.analyze(
                        self.parse_advisory, str(self.worker.scratch), candidate
                    )
                )
            except (
                ValueError,
                TypeError,
                KeyError,
                OSError,
                subprocess.SubprocessError,
            ):
                additional.append(
                    dict(
                        severity="warning",
                        code="SPX-EDITOR-PARSE-UNAVAILABLE",
                        message="parse-only advisory unavailable",
                        path=None,
                        location=None,
                        help=None,
                    )
                )
        rows = [*rows, *additional]
        publication = (
            _publish_indexed(uri, version, candidate, rows, index)
            if index is not None and index.encoding == self.encoding
            else publish(uri, version, candidate, rows, self.encoding)
        )
        for item in publication["params"]["diagnostics"][original:]:
            if not item["code"].startswith("SPX-EDITOR-PARSE"):
                item["data"]["lintEpoch"] = self.epoch + 1
        frame(publication)  # Check the serialized limit before committing.
        self.epoch += 1
        self.docs[uri] = Document(
            candidate, version, publication, self.epoch, previous_tokens
        )
        if review is not None:
            self.docs[uri].review = review
            self.docs[uri].lint_rows = additional
            self.docs[uri].previous_review = baseline
        return publication

    def outline_answer(self, doc, uri, method, params, *, fields_only=False):
        import outline

        if doc.outline is None:
            return [] if method in LIST_METHODS else None
        return outline.answer(
            doc.outline,
            doc.source,
            self.encoding,
            uri,
            method,
            params,
            hierarchical=self.hierarchical,
            fold_limit=self.fold_limit,
            fields_only=fields_only,
        )

    def dispatch(self, message):
        method = message["method"]
        request = "id" in message
        ident = message.get("id")
        params = message.get("params")
        if request:
            if method == "initialize" and self.phase == "start":
                return reply(ident, self.initialize(params))
            if self.phase == "start":
                return failure(ident, -32002, "Server not initialized")
            if method == "shutdown" and self.phase in ("starting", "ready"):
                self.worker.close()
                self.phase = "shutdown"
                return reply(ident, None)
            if self.phase != "ready" or method == "initialize":
                return failure(ident, -32600, "Invalid lifecycle state")
            if method in RENAME_METHODS or method == "textDocument/codeAction":
                if not self.fixes:
                    return failure(
                        ident, -32601, "Versioned document edits unavailable"
                    )
            if self.lint_nonce and method in (
                "semaprax/lintReview",
                "semaprax/lintDelta",
                "semaprax/lintLines",
            ):
                if method == "semaprax/lintReview":
                    from lint_support import lint_pages as provider
                elif method == "semaprax/lintLines":
                    from lint_support import lines as provider
                else:
                    from lint_support import changes as provider
                response = provider.answer(self, ident, obj(params))
                frame(response)
                return response
            if self.pull and method in (
                "workspace/diagnostic",
                "textDocument/diagnostic",
            ):
                return self.pull.answer(self, method, ident, obj(params))
            if self.lint_only:
                return failure(ident, -32601, "Lint-only profile")
            if (
                method == "textDocument/inlayHint"
                and self.group is None
                and self.project is None
            ):
                return failure(ident, -32601, "Module group unavailable")
            if method == "semaprax/contract" and (
                self.project is None or not self.project.contracts
            ):
                return failure(ident, -32601, "Project contracts unavailable")
            if method == "workspace/symbol":
                import relations

                query = obj(params).get("query")
                require(type(query) is str and len(query.encode()) <= 4096)
                partial = "partialResultToken" in params
                token = params.get("partialResultToken")
                if partial:
                    require(
                        (type(token) is int and -(1 << 31) <= token < (1 << 31))
                        or (type(token) is str and len(token.encode()) <= 256)
                    )
                snapshot = self.project.read(self) if self.project else None
                if self.project and snapshot is None:
                    if partial:
                        return failure(ident, -32801, "Content modified")
                    return reply(ident, [])
                docs = {
                    key: doc
                    for key, doc in self.docs.items()
                    if not doc.blocked
                    and (snapshot is None or key not in snapshot.sources)
                    and (self.group is None or key not in self.group.members)
                }
                for doc in docs.values():
                    if doc.outline is None:
                        doc.outline = self.worker.outline(doc.source)
                    if partial:
                        require(doc.outline is not None, "symbol outline unavailable")
                if partial:
                    import modules
                    from wire import MAX_BODY

                    # An extra item detects overflow before any progress is sent.
                    limit = 4097
                    found = []
                    if self.group:
                        live = {
                            u: self.docs[u]
                            for u in self.group.members
                            if u in self.docs and not self.docs[u].blocked
                        }
                        require(
                            len(live) == len(self.group.members)
                            and self.group.projection is not None
                        )
                        found.extend(
                            modules.answer(
                                live,
                                self.group.projection,
                                self.encoding,
                                None,
                                method,
                                params,
                                symbol_limit=limit,
                                strict=True,
                            )
                        )
                    if snapshot:
                        if (
                            not snapshot.agrees(self.docs)
                            or snapshot.status != "verified"
                        ):
                            return failure(ident, -32801, "Content modified")
                        found.extend(snapshot.search(query, self.encoding, limit=limit))
                    found.extend(
                        relations.search(
                            docs, self.encoding, params, limit=limit, strict=True
                        )
                    )
                    require(len(found) <= 4096, "symbol result limit")
                    found.sort(
                        key=lambda row: (
                            row["location"]["uri"],
                            row["location"]["range"]["start"]["line"],
                            row["location"]["range"]["start"]["character"],
                            row["name"],
                        )
                    )
                    packets = [
                        dict(
                            jsonrpc="2.0",
                            method="$/progress",
                            params=dict(token=token, value=found[i : i + 64]),
                        )
                        for i in range(0, len(found), 64)
                    ]
                    packets.append(reply(ident, []))
                    # No partial inventory may escape if any frame or the total is too large.
                    require(
                        sum(len(frame(packet)) for packet in packets) <= MAX_BODY,
                        "symbol response limit",
                    )
                    return packets
                found = (
                    self.group.answer(self.docs, self.encoding, None, method, params)
                    if self.group
                    else []
                )
                if (
                    snapshot
                    and snapshot.agrees(self.docs)
                    and snapshot.status == "verified"
                ):
                    found.extend(snapshot.search(query, self.encoding))
                found.extend(relations.search(docs, self.encoding, params))
                response = reply(ident, found[: relations.MAX_RESULTS])
                frame(response)
                return response
            if (
                method in GROUP_ASSISTANCE
                or method in LIST_METHODS
                or method in TOKENS
                or method in READ_METHODS
                or method in RENAME_METHODS
            ):
                if method in HIERARCHY:
                    identifier = obj(obj(params).get("item"))
                else:
                    identifier = obj(obj(params).get("textDocument"))
                uri = uri_of(identifier)
                doc = self.docs.get(uri)
                empty = [] if method in LIST_METHODS else None
                project_reference_progress = bool(
                    self.project
                    and method == "textDocument/references"
                    and "partialResultToken" in params
                )
                project_hierarchy_progress = bool(
                    self.project
                    and method in HIERARCHY
                    and "partialResultToken" in params
                )
                if project_reference_progress or project_hierarchy_progress:
                    import project_reference_progress as progress

                    progress.token(params)
                if (doc and doc.blocked) or (
                    "version" in identifier
                    and (doc is None or version_of(identifier) != doc.version)
                ):
                    if project_reference_progress or project_hierarchy_progress:
                        return failure(ident, -32801, "Content modified")
                    return reply(ident, empty)
                if self.project and (
                    method in RENAME_METHODS
                    or method in READ_METHODS
                    or method in RELATIONS
                    or method in PROJECT_ARGUMENTS
                    or method == "textDocument/completion"
                    or method == "textDocument/references"
                ):
                    snapshot = self.project.read(self)
                    if snapshot is None:
                        if project_reference_progress or project_hierarchy_progress:
                            return failure(ident, -32801, "Content modified")
                        return reply(ident, empty)
                    if (
                        project_hierarchy_progress
                        and uri not in snapshot.sources
                        and type(identifier.get("data")) is dict
                        and "project" in identifier["data"]
                    ):
                        return failure(ident, -32801, "Content modified")
                    if uri in snapshot.sources:
                        if (
                            snapshot.status == "rejected"
                            and doc is not None
                            and method
                            in ("textDocument/signatureHelp", "textDocument/completion")
                        ):
                            import project_arguments

                            result = project_arguments.answer(
                                self, snapshot, uri, method, params
                            )
                            response = reply(ident, result)
                            frame(response)
                            return response
                        if snapshot.status != "verified" or not snapshot.agrees(
                            self.docs
                        ):
                            if project_reference_progress or project_hierarchy_progress:
                                return failure(ident, -32801, "Content modified")
                            return reply(ident, empty)
                        if project_hierarchy_progress:
                            import project_hierarchy_progress as hierarchy

                            return hierarchy.packets(
                                snapshot,
                                self.docs,
                                self.encoding,
                                uri,
                                method,
                                params,
                                ident,
                            )
                        if project_reference_progress:
                            return progress.packets(
                                snapshot, self.docs, self.encoding, uri, params, ident
                            )
                        if method == "textDocument/completion":
                            import project_completion

                            result = project_completion.answer(
                                self, snapshot, uri, params
                            )
                        elif method in PROJECT_ARGUMENTS:
                            import module_signatures

                            result = module_signatures.answer(
                                self.docs,
                                snapshot.projection,
                                self.encoding,
                                uri,
                                method,
                                params,
                                project=snapshot,
                            )
                        elif method in RENAME_METHODS:
                            import project_rename

                            result = project_rename.answer(
                                self, snapshot, uri, method, params
                            )
                            if isinstance(result, project_rename.Conflict):
                                response = failure(ident, -32803, result.message)
                                response["error"]["data"] = result.data
                                frame(response)
                                return response
                        else:
                            result = snapshot.answer(
                                self.docs, self.encoding, uri, method, params
                            )
                        if method == "textDocument/hover":
                            result = format_hover(result, self.hover_format)
                            if (
                                result is not None
                                and self.hover_format == "markdown"
                                and snapshot.contracts is not None
                            ):
                                from project_contracts import bounded

                                result = bounded(result)
                        response = reply(ident, result)
                        frame(response)
                        return response
                if (
                    method == "semaprax/contract"
                    or doc is None
                    or (
                        doc.project
                        and (
                            method in RENAME_METHODS
                            or method == "textDocument/codeAction"
                        )
                    )
                ):
                    return reply(ident, empty)
                if self.group and uri in self.group.members:
                    result = self.group.answer(
                        self.docs,
                        self.encoding,
                        uri,
                        method,
                        params,
                        self.hierarchical,
                        worker=self.worker,
                        fold_limit=self.fold_limit,
                        sparse=self.sparse_tokens,
                    )
                    if result is None and method in LIST_METHODS:
                        result = []
                    if method == "textDocument/hover":
                        result = format_hover(result, self.hover_format)
                    response = reply(ident, result)
                    frame(response)
                    return response
                if method == "textDocument/inlayHint":
                    return reply(ident, [])
                if method in GROUP_ASSISTANCE:
                    import completion

                    response = reply(
                        ident,
                        completion.answer(
                            self.worker, doc, self.encoding, method, params
                        ),
                    )
                    frame(response)
                    return response
                sites_needed = (
                    method in READ_METHODS
                    or method in RELATIONS
                    or method in TOKENS
                    or method == "textDocument/references"
                )
                if (sites_needed or method in OUTLINE_METHODS) and doc.outline is None:
                    doc.outline = self.worker.outline(doc.source)
                # The call inventory excludes fields. A checked field name
                # already has its exact location and owner in the outline.
                field = None
                if (
                    method in ("textDocument/hover", "textDocument/definition")
                    and doc.sites is None
                    and doc.outline
                    and any(node["kind"] in ("record", "class") for node in doc.outline)
                ):
                    field = self.outline_answer(
                        doc, uri, method, params, fields_only=True
                    )
                if (
                    sites_needed
                    and field is None
                    and doc.sites is None
                    and doc.outline is not None
                    and all(
                        node["kind"] in ("function", "class", "record")
                        for node in doc.outline
                    )
                ):
                    doc.sites = self.worker.symbols(doc.source, doc.outline)
                one_shot = method in RENAME_METHODS or method in (
                    "textDocument/codeAction",
                    "textDocument/formatting",
                )
                common = (
                    self.worker.compiler if one_shot else None,
                    self.worker.scratch if one_shot else None,
                    doc.source,
                    self.encoding,
                )
                if field is not None:
                    result = field
                elif method in RELATIONS:
                    import relations

                    result = relations.answer(doc, uri, self.encoding, method, params)
                elif method in TOKENS:
                    import highlighting

                    result = highlighting.answer(
                        doc,
                        uri,
                        self.encoding,
                        method,
                        params,
                        sparse=self.sparse_tokens,
                    )
                elif method == "textDocument/codeAction":
                    import actions

                    result = actions.offer(
                        *common,
                        doc.publication,
                        params,
                        fix_all_version=doc.version if self.fix_all else None,
                    )
                    context = params.get("context")
                    only = context.get("only") if type(context) is dict else None
                    if (
                        doc.review is not None
                        and not result
                        and not (type(only) is list and actions.FIX_ALL in only)
                    ):
                        from lint_support import lint_fixes

                        result = lint_fixes.offer(*common, doc.publication, params)
                elif method == "textDocument/formatting":
                    import formatting

                    result = formatting.answer(*common)
                elif method in OUTLINE_METHODS or (
                    method in READ_METHODS and doc.sites is None
                ):
                    result = self.outline_answer(doc, uri, method, params)
                elif method == "textDocument/references" and doc.sites is None:
                    result = []
                else:
                    import navigation

                    result = navigation.answer(
                        *common,
                        uri,
                        doc.version,
                        method,
                        params,
                        cached=doc.sites if sites_needed else None,
                    )
                    # Method sites coexist with type and field declarations.
                    # Keep outline navigation for names outside the call index.
                    if result is None and method in READ_METHODS:
                        result = self.outline_answer(doc, uri, method, params)
                if (
                    not result
                    and not doc.project
                    and self.project is None
                    and self.group is None
                    and method
                    in (
                        "textDocument/definition",
                        "textDocument/references",
                        "textDocument/documentHighlight",
                    )
                ):
                    import navigation

                    result = navigation.local_answer(
                        self.worker, doc.source, self.encoding, uri, method, params
                    )
                if method == "textDocument/hover":
                    if (
                        result is None
                        and self.diagnostic_help_hover
                        and self.project is None
                        and (self.group is None or uri not in self.group.members)
                    ):
                        import diagnostic_hover

                        result = diagnostic_hover.answer(
                            doc, uri, self.encoding, params
                        )
                    result = format_hover(result, self.hover_format)
                response = reply(ident, result)
                frame(response)
                return response
            return failure(ident, -32601, "Method not found")
        if method == "initialized" and self.phase == "starting":
            self.phase = "ready"
        elif (
            self.phase == "ready"
            and self.project
            and method == "workspace/didChangeWatchedFiles"
        ):
            # Advisory wake-up only. Never resolve a path from client events.
            return self.project.refresh(self)
        elif self.phase == "ready" and method in (
            "textDocument/didOpen",
            "textDocument/didChange",
            "textDocument/didSave",
            "textDocument/didClose",
        ):
            return self.sync(method, params)
        return None


def serve(
    worker,
    reader,
    writer,
    *,
    project=None,
    wide=False,
    resident=False,
    contracts=False,
    lint_review=False,
    resident_lint=False,
    debounce_ms=None,
    project_process=None,
    parse_advisory=None,
):
    server = Server(
        worker,
        project=project,
        wide=wide,
        resident=resident,
        contracts=contracts,
        lint_review=lint_review,
        resident_lint=resident_lint,
        project_process=project_process,
        parse_advisory=parse_advisory,
    )
    try:
        timed = None
        if debounce_ms is not None:
            require(resident_lint)
            from interactive.dispatch import Timed

            timed = Timed(server, reader, writer, debounce_ms)
        while True:
            message = (
                timed.next()
                if timed
                else read(reader, server.pull.pending if server.pull else None)
            )
            if message is None:
                return 1
            if "method" not in message:
                refresh = server.pull.acknowledge()
                if refresh:
                    writer.write(frame(refresh))
                    writer.flush()
                continue
            if message["method"] == "exit" and "id" not in message:
                return 0 if server.phase == "shutdown" else 1
            snapshot = (
                server.project_snapshot
                if server.project
                else server.group.snapshot
                if server.group and server.pull
                else None
            )
            try:
                response = server.dispatch(message)
            except ValueError:
                if worker.closed:
                    raise
                response = (
                    failure(message["id"], -32602, "Invalid params")
                    if "id" in message
                    else server.rejection()
                )
            if server.pull and "id" not in message:
                response = server.pull.notifications(server, snapshot, response)
            if response is not None:
                for packet in response if type(response) is list else [response]:
                    writer.write(frame(packet))
                writer.flush()
    finally:
        if server.project:
            server.project.close()
        worker.abort()
