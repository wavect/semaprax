"""Apply ranges immediately and defer only standalone analysis."""

from interactive.bursts import Reader, Scheduler, TIMEOUT
from positions import changes
from session import obj, uri_of, version_of
from wire import frame, require


class Timed:
    def __init__(self, server, reader, writer, delay_ms):
        self.server = server
        self.reader = Reader(reader)
        self.writer = writer
        self.pending = Scheduler(delay_ms)

    def send(self, message):
        self.writer.write(frame(message))
        self.writer.flush()

    def reject(self):
        for packet in self.server.rejection():
            self.send(packet)

    def commit(self, uri, candidate):
        version, source = candidate
        try:
            result = self.server.sync(
                "textDocument/didChange",
                dict(
                    textDocument=dict(uri=uri, version=version),
                    contentChanges=[dict(text=source.decode())],
                ),
            )
        except ValueError:
            if self.server.worker.closed:
                raise
            self.reject()
            return
        if not self.server.pull and result is not None:
            self.send(result)

    def stage(self, uri, doc, identifier, params):
        pending = self.pending.get(uri)
        latest, source = pending if pending is not None else (doc.version, doc.source)
        try:
            version = version_of(identifier)
            if version <= latest:
                return
            latest = version
            edits = params.get("contentChanges")
            require(type(edits) is list and edits)
            # Only a complete replacement can re-establish relative positions.
            if doc.blocked and pending is None:
                require(type(edits[0]) is dict and set(edits[0]) == {"text"})
            source = changes(source, edits, self.server.encoding)
            self.pending.put(uri, (version, source))
        except ValueError:
            self.pending.cancel(uri)
            doc.block()
            doc.version = latest
            raise

    def intercept(self, message):
        method = message["method"]
        if "id" in message:
            if method == "shutdown":
                self.pending.clear()
            else:
                # Workspace reads, navigation and actions must never consult
                # a mixture of queued edits and stale document publications.
                for uri, candidate in self.pending.drain(force=True):
                    self.commit(uri, candidate)
            return False
        if method not in (
            "textDocument/didChange",
            "textDocument/didSave",
            "textDocument/didClose",
        ):
            return False
        params = obj(message.get("params"))
        identifier = obj(params.get("textDocument"))
        uri = uri_of(identifier)
        doc = self.server.docs.get(uri)
        require(doc is not None)
        if method == "textDocument/didChange":
            self.stage(uri, doc, identifier, params)
            return True
        pending = self.pending.get(uri)
        self.pending.cancel(uri)
        if pending and method == "textDocument/didSave":
            version, source = pending
            if "text" in params and params["text"] != source.decode():
                doc.block()
                doc.version = version
                self.reject()
                return True
            self.commit(uri, pending)
        return False

    def next(self):
        while True:
            for uri, candidate in self.pending.drain():
                self.commit(uri, candidate)
            message = self.reader.read(self.pending.deadline())
            if message is TIMEOUT:
                continue
            if message is None or self.server.phase != "ready":
                return message
            try:
                if not self.intercept(message):
                    return message
            except ValueError:
                if self.server.worker.closed or "id" in message:
                    raise
                self.reject()
