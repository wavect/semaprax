"""Opt-in real-compiler LSP relation and snapshot-binding controls."""

import os
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).parent))
from test_live import Client
from positions import Index

SOURCE = (
    b'module probe;\n@id("probe.score") fn score(x:i64)->i64 {x}\n'
    b'@id("app.main") fn main()->i64 { score(1)+score(2) }\n'
)


def apply_delta(before, edits):
    data = list(before)
    for edit in reversed(edits):
        data[edit["start"] : edit["start"] + edit["deleteCount"]] = edit.get("data", [])
    return data


@unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
class RelationsLiveTests(unittest.TestCase):
    def test_relations_across_changes_and_reopen(self):
        compiler = Path(os.environ["SPX"]).resolve()
        with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR")) as temp:
            root = Path(temp)
            scratch = root / "scratch"
            scratch.mkdir()
            paths = [root / "first.spx", root / "second.spx"]
            for encoding in ("utf-16", "utf-8"):
                with self.subTest(encoding=encoding):
                    client = Client(compiler, scratch)
                    try:
                        self.exercise(client, [p.as_uri() for p in paths], encoding)
                    finally:
                        client.close()
                    self.assertTrue(all(not path.exists() for path in paths))

    def exercise(self, client, uris, encoding):
        serial = 0

        def request(method, params):
            nonlocal serial
            serial += 1
            client.send(method, params, serial)
            result = client.receive()
            self.assertEqual(result.get("id"), serial)
            self.assertNotIn("error", result)
            return result["result"]

        capabilities = {
            "general": {"positionEncodings": [encoding]},
            "textDocument": {
                "semanticTokens": {
                    "requests": {"range": True, "full": {"delta": True}},
                    "tokenTypes": [],
                    "tokenModifiers": [],
                    "formats": ["relative"],
                }
            },
        }
        initialized = request("initialize", {"capabilities": capabilities})
        self.assertEqual(initialized["capabilities"]["positionEncoding"], encoding)
        client.send("initialized", {})
        for uri in uris:
            client.send(
                "textDocument/didOpen",
                {
                    "textDocument": {
                        "uri": uri,
                        "languageId": "semaprax",
                        "version": 1,
                        "text": SOURCE.decode(),
                    }
                },
            )
            publication = client.receive()
            self.assertEqual(publication["method"], "textDocument/publishDiagnostics")
            self.assertEqual(publication["params"]["uri"], uri)
        uri, second_uri = uris
        document = {"textDocument": {"uri": uri}}
        index = Index(SOURCE, encoding)
        # The id string also contains "score"; choose the declaration and two calls.
        names = [
            SOURCE.index(b"score(x"),
            SOURCE.index(b"score(1"),
            SOURCE.index(b"score(2"),
        ]
        at_call = {**document, "position": index.position(names[1])}
        callee = request("textDocument/prepareCallHierarchy", at_call)
        self.assertEqual(len(callee), 1)
        self.assertEqual(callee[0]["name"], "score")
        self.assertEqual(
            callee[0]["selectionRange"], index.range(names[0], names[0] + 5)
        )
        incoming = request("callHierarchy/incomingCalls", {"item": callee[0]})
        self.assertEqual(len(incoming), 1)
        self.assertEqual(incoming[0]["from"]["name"], "main")
        self.assertEqual(
            incoming[0]["fromRanges"], [index.range(n, n + 5) for n in names[1:]]
        )
        main = request(
            "textDocument/prepareCallHierarchy",
            {**document, "position": index.position(SOURCE.index(b"main()"))},
        )
        outgoing = request("callHierarchy/outgoingCalls", {"item": main[0]})
        self.assertEqual(len(outgoing), 1)
        self.assertEqual(outgoing[0]["to"]["name"], "score")
        self.assertEqual(
            outgoing[0]["fromRanges"], [index.range(n, n + 5) for n in names[1:]]
        )
        highlights = request("textDocument/documentHighlight", at_call)
        self.assertEqual(
            highlights, [{"range": index.range(n, n + 5), "kind": 1} for n in names]
        )
        found = request("workspace/symbol", {"query": "score"})
        self.assertEqual({row["location"]["uri"] for row in found}, set(uris))

        initial = request("textDocument/semanticTokens/full", document)
        self.assertTrue(initial["data"])
        client.send(
            "textDocument/didChange",
            {
                "textDocument": {"uri": uri, "version": 1},
                "contentChanges": [{"text": "stale"}],
            },
        )
        same = request(
            "textDocument/semanticTokens/full/delta",
            {**document, "previousResultId": initial["resultId"]},
        )
        self.assertEqual(same["edits"], [])
        self.assertEqual(
            len(request("callHierarchy/incomingCalls", {"item": callee[0]})), 1
        )
        renamed = SOURCE.replace(b"score", b"estimate")
        client.send(
            "textDocument/didChange",
            {
                "textDocument": {"uri": uri, "version": 2},
                "contentChanges": [{"text": renamed.decode()}],
            },
        )
        publication = client.receive()
        self.assertEqual(publication["params"]["version"], 2)
        self.assertEqual(
            request("callHierarchy/incomingCalls", {"item": callee[0]}), []
        )
        self.assertEqual(request("callHierarchy/outgoingCalls", {"item": main[0]}), [])
        delta = request(
            "textDocument/semanticTokens/full/delta",
            {**document, "previousResultId": initial["resultId"]},
        )
        current = request("textDocument/semanticTokens/full", document)
        self.assertEqual(apply_delta(initial["data"], delta["edits"]), current["data"])
        self.assertNotEqual(initial["resultId"], current["resultId"])
        renamed_index = Index(renamed, encoding)
        new_at = {
            **document,
            "position": renamed_index.position(renamed.index(b"estimate(1")),
        }
        new_item = request("textDocument/prepareCallHierarchy", new_at)[0]
        self.assertEqual(new_item["name"], "estimate")
        self.assertEqual(len(request("textDocument/documentHighlight", new_at)), 3)
        found = request("workspace/symbol", {"query": "score"})
        self.assertEqual([row["location"]["uri"] for row in found], [second_uri])

        bad_range = {
            "start": {"line": 999, "character": 0},
            "end": {"line": 999, "character": 0},
        }
        client.send(
            "textDocument/didChange",
            {
                "textDocument": {"uri": uri, "version": 3},
                "contentChanges": [{"range": bad_range, "text": "x"}],
            },
        )
        self.assertEqual(client.receive()["method"], "window/logMessage")
        client.expect_clear(uri)
        self.assertEqual(request("callHierarchy/incomingCalls", {"item": new_item}), [])
        self.assertEqual(request("callHierarchy/outgoingCalls", {"item": new_item}), [])
        self.assertEqual(request("textDocument/documentHighlight", new_at), [])
        self.assertEqual(
            [
                row["location"]["uri"]
                for row in request("workspace/symbol", {"query": "score"})
            ],
            [second_uri],
        )
        client.send("textDocument/didClose", document)
        self.assertEqual(client.receive()["params"]["diagnostics"], [])
        client.send(
            "textDocument/didOpen",
            {
                "textDocument": {
                    "uri": uri,
                    "languageId": "semaprax",
                    "version": 1,
                    "text": SOURCE.decode(),
                }
            },
        )
        self.assertEqual(client.receive()["method"], "textDocument/publishDiagnostics")
        fallback = request(
            "textDocument/semanticTokens/full/delta",
            {**document, "previousResultId": initial["resultId"]},
        )
        self.assertIn("data", fallback)
        self.assertNotEqual(fallback["resultId"], initial["resultId"])
        self.assertEqual(
            request("callHierarchy/incomingCalls", {"item": callee[0]}), []
        )
        self.assertEqual(request("callHierarchy/outgoingCalls", {"item": main[0]}), [])
        self.assertIsNone(request("shutdown", {}))
        client.send("exit")
        self.assertEqual(client.proc.wait(timeout=30), 0)


if __name__ == "__main__":
    unittest.main()
