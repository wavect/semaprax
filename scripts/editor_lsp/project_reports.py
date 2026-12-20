"""Publish one coherent project check and retain only diagnostic rows."""

from positions import Index
from projection import digest, publish
from wire import frame


class State:
    def __init__(self, identity, reports):
        self.identity = identity
        self.reports = reports
        self.ids = {}


def _diagnostic(code, message, where=None):
    zero = dict(line=0, character=0)
    return dict(
        range=where or dict(start=zero, end=zero),
        source="semaprax",
        severity=1,
        code=code,
        message=message,
    )


def _reports(snapshot, members, docs, encoding):
    if snapshot is None or not snapshot.agrees(docs):
        issue = _diagnostic(
            "project-unavailable",
            "The project could not be authenticated or synchronized. Recheck the manifest and open buffers.",
        )
        return {uri: [issue] for uri in members}
    reports = {uri: [] for uri in members}
    if snapshot.status == "verified":
        return reports
    for row in snapshot.diagnostics:
        slot = row["doc"]
        if slot is None:
            for issues in reports.values():
                issues.append(_diagnostic(row["code"], row["message"]))
            continue
        uri = members[slot]
        where = None
        if row["start"] is not None:
            where = Index(snapshot.sources[uri], encoding).range(
                row["start"], row["end"]
            )
        reports[uri].append(_diagnostic(row["code"], row["message"], where))
    for issues in reports.values():
        if not issues:
            issues.append(
                _diagnostic(
                    "project-rejected",
                    "Another project source failed verification. Project navigation is unavailable.",
                )
            )
    return reports


def refresh(snapshot, server):
    docs = server.docs
    members = list(snapshot.sources if snapshot else docs)
    reports = _reports(snapshot, members, docs, server.encoding)
    identity = (
        snapshot.base_revision if snapshot else None,
        snapshot.revision if snapshot else None,
        tuple(
            (
                uri,
                digest(snapshot.sources[uri]) if snapshot else None,
                (docs[uri].epoch, docs[uri].version, docs[uri].blocked)
                if uri in docs
                else None,
            )
            for uri in members
        ),
    )
    state = server.project_snapshot
    if state is None or state.identity != identity or state.reports != reports:
        state = State(identity, reports)
    pending = []
    for uri, doc in docs.items():
        member = uri in reports
        if member:
            packet = dict(
                jsonrpc="2.0",
                method="textDocument/publishDiagnostics",
                params=dict(uri=uri, version=doc.version, diagnostics=reports[uri]),
            )
        elif doc.blocked or (not doc.project and doc.publication is not None):
            continue
        else:
            packet = publish(
                uri,
                doc.version,
                doc.source,
                server.worker.check(doc.source),
                server.encoding,
            )
        frame(packet)
        pending.append((doc, member, packet))
    updates = []
    for doc, member, packet in pending:
        if doc.publication != packet or doc.project != member:
            doc.diagnostic_id = None
            doc.publication = packet
            updates.append(packet)
        doc.project = member
    server.project_snapshot = state
    return updates
