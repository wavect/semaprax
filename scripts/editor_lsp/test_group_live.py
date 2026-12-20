"""Opt-in live module group, alias, snapshot and recovery controls."""

import os
from pathlib import Path
import tempfile
import unittest

from positions import Index
from test_live import Client

PROVIDER = b'module core;\n@id("core.score") fn score(x:i64)->i64 { x }\n@id("core.main") fn main()->i64 { 0 }\n'
CONSUMER = b'module app;\nuse function @id("core.score") from core as compute;\n@id("app.score") fn score(x:i64)->i64 { x }\n@id("app.main") fn main()->i64 { compute(1) + compute(2) + score(3) }\n'


@unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
class GroupLiveTests(unittest.TestCase):
    def test_group_lifecycle_and_alias_navigation(self):
        compiler = Path(os.environ["SPX"]).resolve()
        with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR")) as root:
            root = Path(root)
            scratch = root / "scratch"
            scratch.mkdir()
            paths = [root / "provider.spx", root / "consumer.spx"]
            for encoding in ("utf-16", "utf-8"):
                with self.subTest(encoding=encoding):
                    client = Client(compiler, scratch)
                    try:
                        self.exercise(client, [p.as_uri() for p in paths], encoding)
                    finally:
                        client.close()
            self.assertTrue(all(not path.exists() for path in paths))

    def exercise(self, client, uris, encoding):
        provider, consumer = uris
        serial = 0

        def request(method, params):
            nonlocal serial
            serial += 1
            client.send(method, params, serial)
            response = client.receive()
            self.assertEqual(response.get("id"), serial, response)
            self.assertNotIn("error", response)
            return response["result"]

        def publication(uri, version, severity=None, code=None):
            message = client.receive()
            self.assertEqual(message["method"], "textDocument/publishDiagnostics")
            params = message["params"]
            self.assertEqual(params["uri"], uri)
            if version is not None:
                self.assertEqual(params["version"], version)
            rows = params["diagnostics"]
            if severity is None:
                self.assertEqual(rows, [])
            else:
                self.assertTrue(
                    any(
                        row.get("severity") == severity and row.get("code") == code
                        for row in rows
                    ),
                    rows,
                )
            return message

        def open_doc(uri, source, version=1):
            client.send(
                "textDocument/didOpen",
                {
                    "textDocument": {
                        "uri": uri,
                        "languageId": "semaprax",
                        "version": version,
                        "text": source.decode(),
                    }
                },
            )

        def change(uri, source, version):
            client.send(
                "textDocument/didChange",
                {
                    "textDocument": {"uri": uri, "version": version},
                    "contentChanges": [{"text": source.decode()}],
                },
            )

        def position(uri, source, offset):
            return {
                "textDocument": {"uri": uri},
                "position": Index(source, encoding).position(offset),
            }

        result = request(
            "initialize",
            {
                "capabilities": {
                    "general": {"positionEncodings": [encoding]},
                    "workspace": {"workspaceEdit": {"documentChanges": True}},
                },
                "initializationOptions": {"semapraxModules": uris},
            },
        )
        self.assertEqual(result["capabilities"]["positionEncoding"], encoding)
        client.send("initialized", {})
        open_doc(provider, PROVIDER)
        publication(provider, 1, 3, "modules-incomplete")
        open_doc(consumer, CONSUMER)
        publication(provider, 1)
        publication(consumer, 1)

        alias = CONSUMER.index(b"compute(1)")
        local = CONSUMER.index(b"score(3)")
        alias_at = position(consumer, CONSUMER, alias)
        local_at = position(consumer, CONSUMER, local)
        score_start = PROVIDER.index(b"score(x")
        provider_range = Index(PROVIDER, encoding).range(score_start, score_start + 5)
        target = request("textDocument/definition", alias_at)
        self.assertEqual(target, {"uri": provider, "range": provider_range})
        local_target = request("textDocument/definition", local_at)
        self.assertEqual(local_target["uri"], consumer)
        self.assertNotEqual(local_target, target)
        refs = request(
            "textDocument/references",
            {**alias_at, "context": {"includeDeclaration": True}},
        )
        self.assertEqual(
            [r["uri"] for r in refs], [provider, consumer, consumer, consumer]
        )
        self.assertEqual(
            len(
                request(
                    "textDocument/references",
                    {**alias_at, "context": {"includeDeclaration": False}},
                )
            ),
            2,
        )
        item = request("textDocument/prepareCallHierarchy", alias_at)[0]
        incoming = request("callHierarchy/incomingCalls", {"item": item})
        self.assertEqual(len(incoming), 1)
        self.assertEqual(incoming[0]["from"]["uri"], consumer)
        self.assertEqual(len(incoming[0]["fromRanges"]), 2)
        self.assertEqual(
            request(
                "textDocument/codeAction",
                {
                    "textDocument": {"uri": consumer},
                    "range": Index(CONSUMER, encoding).range(alias, alias + 7),
                    "context": {"diagnostics": []},
                },
            ),
            [],
        )

        changed = PROVIDER + b"// edited\n"
        change(provider, changed, 2)
        publication(provider, 2)
        self.assertEqual(request("callHierarchy/incomingCalls", {"item": item}), [])
        current = request("textDocument/prepareCallHierarchy", alias_at)[0]
        self.assertEqual(
            len(request("callHierarchy/incomingCalls", {"item": current})), 1
        )

        change(provider, b"module ?", 3)
        publication(provider, 3, 1, "modules-unavailable")
        publication(consumer, 1, 1, "modules-unavailable")
        self.assertIsNone(request("textDocument/definition", alias_at))
        self.assertEqual(request("callHierarchy/incomingCalls", {"item": current}), [])
        change(provider, changed, 4)
        publication(provider, 4)
        publication(consumer, 1)
        reopened_item = request("textDocument/prepareCallHierarchy", alias_at)[0]

        client.send("textDocument/didClose", {"textDocument": {"uri": consumer}})
        publication(consumer, None)
        publication(provider, 4, 3, "modules-incomplete")
        self.assertEqual(
            request("callHierarchy/incomingCalls", {"item": reopened_item}), []
        )
        open_doc(consumer, CONSUMER)
        publication(provider, 4)
        publication(consumer, 1)
        self.assertEqual(
            request("callHierarchy/incomingCalls", {"item": reopened_item}), []
        )
        self.assertEqual(request("textDocument/definition", alias_at), target)
        client.send(
            "textDocument/didChange",
            {"textDocument": {"uri": provider, "version": 5}, "contentChanges": []},
        )
        self.assertEqual(client.receive()["method"], "window/logMessage")
        publication(provider, 5, 3, "modules-incomplete")
        publication(consumer, 1, 3, "modules-incomplete")
        self.assertIsNone(request("textDocument/definition", alias_at))
        change(provider, changed, 6)
        publication(provider, 6)
        publication(consumer, 1)
        self.assertEqual(request("textDocument/definition", alias_at), target)
        self.assertIsNone(
            request(
                "textDocument/definition",
                {**alias_at, "textDocument": {"uri": consumer, "version": 2}},
            )
        )
        self.assertIsNone(request("shutdown", {}))
        client.send("exit")
        self.assertEqual(client.proc.wait(timeout=30), 0)


if __name__ == "__main__":
    unittest.main()
