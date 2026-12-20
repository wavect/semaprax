"""LSP 3.17 diagnostic reads over synchronized buffers and explicit projects."""

from session import failure, obj, reply, uri_of, version_of
from wire import compact, frame, require, MAX_BODY


def result_id(value):
    require(type(value) is str and len(value.encode()) <= 256)
    return value


def report(server, uri, previous):
    doc = server.docs.get(uri)
    state = server.project_snapshot
    if state and uri in state.reports and not (doc and doc.blocked):
        if uri not in state.ids:
            server.pull.counter += 1
            state.ids[uri] = str(server.pull.counter)
        return projection(server, state.ids[uri], previous, state.reports[uri])
    if doc is None or doc.blocked or doc.publication is None:
        return dict(kind="full", items=[])
    group = server.group
    snapshot = group.snapshot if group and uri in group.members else None
    data = doc.publication["params"]
    require(data["uri"] == uri and data["version"] == doc.version)
    # Each accepted edit replaces the Document. A group can also change
    # without replacing this member, even if its own diagnostics stay empty.
    if doc.diagnostic_id is None or doc.diagnostic_id[0] != snapshot:
        server.pull.counter += 1
        doc.diagnostic_id = (snapshot, str(server.pull.counter))
    return projection(server, doc.diagnostic_id[1], previous, data["diagnostics"])


def projection(server, current, previous, items):
    if current == previous:
        return dict(kind="unchanged", resultId=current)
    if server.pull.compact:
        items = [{k: row[k] for k in ("range", "severity", "message")} for row in items]
    return dict(kind="full", resultId=current, items=items)


class Diagnostics:
    def __init__(self, refresh, compact):
        self.compact = compact
        self.refresh = refresh
        self.pending = None
        self.dirty = False
        self.serial = 0
        self.counter = 0

    def request(self):
        self.serial += 1
        self.pending = f"diagnostics-{self.serial}"
        self.dirty = False
        return dict(
            jsonrpc="2.0", id=self.pending, method="workspace/diagnostic/refresh"
        )

    def acknowledge(self):
        self.pending = None
        if self.dirty:
            return self.request()

    def notifications(self, server, snapshot, response):
        packets = response if type(response) is list else [response]
        kept = [
            p
            for p in packets
            if p and p.get("method") != "textDocument/publishDiagnostics"
        ]
        changed = (server.group and snapshot != server.group.snapshot) or (
            server.project and snapshot is not server.project_snapshot
        )
        if self.refresh and changed:
            if self.pending is None:
                kept.append(self.request())
            else:
                self.dirty = True
        return kept

    def answer(self, server, method, ident, params):
        require("identifier" not in params)
        if server.project:
            server.project.refresh(server)
        if method == "textDocument/diagnostic":
            key = obj(params.get("textDocument"))
            uri = uri_of(key)
            doc = server.docs.get(uri)
            if doc and (
                doc.blocked or ("version" in key and version_of(key) != doc.version)
            ):
                return failure(ident, -32801, "Content modified")
            previous = (
                result_id(params["previousResultId"])
                if "previousResultId" in params
                else None
            )
            packet = reply(ident, report(server, uri, previous))
            frame(packet)
            return packet

        rows = params.get("previousResultIds")
        require(type(rows) is list and len(rows) <= (32 if server.project else 16))
        previous = {}
        for row in rows:
            uri = uri_of(obj(row))
            require(uri not in previous)
            previous[uri] = result_id(row.get("value"))
        partial = "partialResultToken" in params
        token = params.get("partialResultToken")
        if partial:
            require(
                (type(token) is int and -(1 << 31) <= token < (1 << 31))
                or (type(token) is str and len(token.encode()) <= 256)
            )
        live = {k for k, d in server.docs.items() if not d.blocked}
        if server.project_snapshot:
            live.update(
                uri for uri in server.project_snapshot.reports if uri not in server.docs
            )
        items = []
        packets = []
        size = 0
        for uri in sorted(live | previous.keys()):
            doc = server.docs.get(uri)
            item = dict(
                uri=uri,
                version=doc.version if doc else None,
                **report(server, uri, previous.get(uri)),
            )
            if partial:
                packets.append(
                    dict(
                        jsonrpc="2.0",
                        method="$/progress",
                        params=dict(token=token, value=dict(items=[item])),
                    )
                )
            else:
                size += len(compact(item))
                require(size <= MAX_BODY)
                items.append(item)
        packets.append(reply(ident, dict(items=items)))
        # Validate even the last progress frame before the first byte leaves.
        for packet in packets:
            frame(packet)
        return packets
