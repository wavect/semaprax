#!/usr/bin/env python3
"""Read-only, single-client LSP diagnostics for standalone SEMAPRAX buffers."""

import argparse
from dataclasses import dataclass
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import actions  # noqa: E402
from positions import changes, MAX_SOURCE  # noqa: E402
from projection import publish  # noqa: E402
from wire import frame, read, require  # noqa: E402
from worker import Worker  # noqa: E402


@dataclass
class Document:
    source: bytes
    version: int
    publication: dict
    blocked: bool = False


def reply(ident, result):
    return dict(jsonrpc="2.0", id=ident, result=result)


def failure(ident, code, message):
    return dict(jsonrpc="2.0", id=ident, error=dict(code=code, message=message))


def obj(value):
    require(type(value) is dict)
    return value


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


class Server:
    def __init__(self, worker):
        self.worker = worker
        self.docs = {}
        self.phase = "start"
        self.encoding = "utf-16"
        self.fixes = False

    def initialize(self, params):
        capabilities = obj(obj(params).get("capabilities", {}))
        encodings = obj(capabilities.get("general", {})).get("positionEncodings", [])
        require(type(encodings) is list and all(type(e) is str for e in encodings))
        edit = obj(obj(capabilities.get("workspace", {})).get("workspaceEdit", {}))
        self.fixes = edit.get("documentChanges") is True
        self.encoding = next(
            (e for e in encodings if e in ("utf-16", "utf-8")), "utf-16"
        )
        self.phase = "starting"
        return dict(
            capabilities=dict(
                positionEncoding=self.encoding,
                textDocumentSync=dict(
                    openClose=True, change=2, save=dict(includeText=False)
                ),
                codeActionProvider=self.fixes,
            ),
            serverInfo=dict(name="semaprax-standalone"),
        )

    def sync(self, method, params):
        identifier = obj(obj(params).get("textDocument"))
        uri = uri_of(identifier)
        doc = self.docs.get(uri)
        if method == "textDocument/didClose":
            require(doc is not None)
            del self.docs[uri]
            return dict(
                jsonrpc="2.0",
                method="textDocument/publishDiagnostics",
                params=dict(uri=uri, diagnostics=[]),
            )
        if method == "textDocument/didSave":
            require(doc is not None and not doc.blocked)
            if "text" in params and params["text"] != doc.source.decode():
                doc.blocked = True
                return warning()
            return None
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
                doc.blocked = True
                raise
            if version <= doc.version:
                return None
            # A dropped update invalidates subsequent relative positions. Only
            # a newer complete snapshot or close/open can restore the chain.
            edits = params.get("contentChanges")
            resync = doc.blocked
            doc.blocked = True
            doc.version = version
            require(type(edits) is list and edits)
            if resync:
                require(type(edits[0]) is dict and set(edits[0]) == {"text"})
            candidate = changes(doc.source, edits, self.encoding)
        require(len(candidate) <= MAX_SOURCE)
        rows = self.worker.check(candidate)
        publication = publish(uri, version, candidate, rows, self.encoding)
        frame(publication)  # Check the serialized limit before committing.
        self.docs[uri] = Document(candidate, version, publication)
        return publication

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
            if method == "textDocument/codeAction" and self.fixes:
                uri = uri_of(obj(obj(params).get("textDocument")))
                doc = self.docs.get(uri)
                if doc is None or doc.blocked:
                    return reply(ident, [])
                return reply(
                    ident,
                    actions.offer(
                        self.worker.compiler,
                        self.worker.scratch,
                        doc.source,
                        self.encoding,
                        doc.publication,
                        params,
                    ),
                )
            return failure(ident, -32601, "Method not found")
        if method == "initialized" and self.phase == "starting":
            self.phase = "ready"
        elif self.phase == "ready" and method in (
            "textDocument/didOpen",
            "textDocument/didChange",
            "textDocument/didSave",
            "textDocument/didClose",
        ):
            return self.sync(method, params)
        return None


def serve(worker, reader, writer):
    server = Server(worker)
    try:
        while True:
            message = read(reader)
            if message is None:
                return 1
            if message["method"] == "exit" and "id" not in message:
                return 0 if server.phase == "shutdown" else 1
            try:
                response = server.dispatch(message)
            except ValueError:
                if worker.closed:
                    raise
                response = (
                    failure(message["id"], -32602, "Invalid params")
                    if "id" in message
                    else warning()
                )
            if response is not None:
                writer.write(frame(response))
                writer.flush()
    finally:
        worker.abort()


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    try:
        return serve(
            Worker(args.compiler, args.scratch), sys.stdin.buffer, sys.stdout.buffer
        )
    except (ValueError, OSError) as exc:
        print(f"SEMAPRAX language server stopped: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
