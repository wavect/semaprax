"""The adapter and `semaprax lsp` give the same call hierarchy on one Project."""

import json
import os
import subprocess
import unittest

import test_live
import test_project_relations
from positions import Index


class Server(test_live.Client):
    """The frame reader of the live tests over the compiler's own server."""

    def __init__(self, compiler):
        self.proc = subprocess.Popen(
            [str(compiler), "lsp"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            bufsize=0,
        )
        self.buffer = bytearray()

    def receive(self):
        while True:
            message = super().receive()
            if "id" in message:
                return message


def text(value):
    return json.dumps(value, sort_keys=True)


def rows(answer, key):
    """What a client shows. The two servers bind `data` in their own way."""
    return sorted(
        (
            row[key]["data"]["id"],
            row[key]["name"],
            row[key]["uri"],
            text(row[key]["range"]),
            text(row[key]["selectionRange"]),
            sorted(text(entry) for entry in row["fromRanges"]),
        )
        for row in answer
    )


@unittest.skipUnless(os.environ.get("SPX"), "SPX required")
class Agreement(test_project_relations.ProjectRelations):
    def ask_server(self, method, **params):
        self.seq += 1
        self.server.send(method, params, self.seq)
        reply = self.server.receive()
        self.assertEqual(reply.get("id"), self.seq, reply)
        return reply["result"]

    def test_call_hierarchy_agrees_for_every_function(self):
        self.begin("utf-16")
        self.server = Server(os.environ["SPX"])
        self.addCleanup(self.server.close)
        self.ask_server("initialize", rootUri=self.root.as_uri(), capabilities={})
        self.server.send("initialized", {})
        seen = edges = 0
        for name in ("app", "core", "extra", "tests"):
            data = self.path(name).read_bytes()
            document = dict(uri=self.uri(name), version=1, text=data.decode())
            self.server.send(
                "textDocument/didOpen",
                dict(textDocument=dict(document, languageId="semaprax")),
            )
            start = data.find(b"\nfn ")
            while start >= 0:
                position = Index(data, "utf-16").position(start + 4)
                at = dict(
                    textDocument=dict(uri=self.uri(name)),
                    position=position,
                )
                (left,) = self.ask("textDocument/prepareCallHierarchy", **at)
                (right,) = self.ask_server("textDocument/prepareCallHierarchy", **at)
                for key in ("name", "kind", "uri", "range", "selectionRange"):
                    self.assertEqual(left[key], right[key])
                for method, key in (("incomingCalls", "from"), ("outgoingCalls", "to")):
                    ours = self.ask("callHierarchy/" + method, item=left)
                    theirs = self.ask_server("callHierarchy/" + method, item=right)
                    self.assertEqual(rows(ours, key), rows(theirs, key))
                    edges += len(ours)
                seen += 1
                start = data.find(b"\nfn ", start + 1)
        self.assertGreaterEqual(seen, 9)
        self.assertGreaterEqual(edges, 10)
        self.end()


# Only the comparison runs here; the base class has its own module.
for _name in dir(test_project_relations.ProjectRelations):
    if _name.startswith("test_"):
        setattr(Agreement, _name, None)
del _name


if __name__ == "__main__":
    unittest.main()
