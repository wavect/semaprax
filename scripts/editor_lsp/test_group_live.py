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
        self.run_profile("direct")

    def test_review_group_callbacks(self):
        self.run_profile("review")

    def run_profile(self, profile):
        compiler = Path(os.environ["SPX"]).resolve()
        with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR")) as root:
            root = Path(root)
            scratch = root / "scratch"
            scratch.mkdir()
            paths = [root / "provider.spx", root / "consumer.spx"]
            for encoding in ("utf-16", "utf-8", "utf-32"):
                with self.subTest(encoding=encoding):
                    client = Client(compiler, scratch)
                    try:
                        self.exercise(
                            client, [p.as_uri() for p in paths], encoding, profile
                        )
                    finally:
                        client.close()
            self.assertTrue(all(not path.exists() for path in paths))

    def exercise(self, client, uris, encoding, profile):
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
                "initializationOptions": {
                    "semapraxModules": uris,
                    "semapraxModuleProfile": profile,
                },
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
        serial += 1
        client.send(
            "workspace/symbol",
            {"query": "score", "partialResultToken": "group"},
            serial,
        )
        progress = client.receive()
        self.assertEqual(progress.get("method"), "$/progress", progress)
        self.assertEqual(progress["params"]["token"], "group")
        streamed = [item["location"] for item in progress["params"]["value"]]
        self.assertEqual([row["uri"] for row in streamed], [consumer, provider])
        self.assertEqual(streamed[1], target)
        self.assertEqual(client.receive(), dict(jsonrpc="2.0", id=serial, result=[]))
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

        document = {"textDocument": {"uri": consumer}}
        first_tokens = request("textDocument/semanticTokens/full", document)
        self.assertEqual(len(first_tokens["data"]), 6 * 5)
        changed = PROVIDER + b"// edited\n"
        change(provider, changed, 2)
        publication(provider, 2)
        self.assertEqual(request("callHierarchy/incomingCalls", {"item": item}), [])
        current = request("textDocument/prepareCallHierarchy", alias_at)[0]
        self.assertEqual(
            len(request("callHierarchy/incomingCalls", {"item": current})), 1
        )

        renewed = request(
            "textDocument/semanticTokens/full/delta",
            {**document, "previousResultId": first_tokens["resultId"]},
        )
        self.assertEqual(renewed["data"], first_tokens["data"])
        self.assertNotEqual(renewed["resultId"], first_tokens["resultId"])
        malformed = "// 🌱\nmodule ?".encode()
        change(provider, malformed, 3)
        failure = publication(provider, 3, 1, "modules-unavailable")
        peer = publication(consumer, 1, 1, "modules-unavailable")
        primary = [
            d for d in failure["params"]["diagnostics"] if d["code"].startswith("SPX-")
        ]
        if profile == "review":
            self.assertEqual(len(primary), 1)
            self.assertEqual(
                primary[0]["range"],
                Index(malformed, encoding).range(len(malformed) - 1, len(malformed)),
            )
        else:
            self.assertEqual(primary, [])
        self.assertEqual(len(peer["params"]["diagnostics"]), 1)
        self.assertIsNone(request("textDocument/semanticTokens/full", document))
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
        before = request("textDocument/semanticTokens/full", document)
        scoped = request("textDocument/rename", {**alias_at, "newName": "calculate"})
        self.assertEqual(
            [x["textDocument"] for x in scoped["documentChanges"]],
            [{"uri": consumer, "version": 1}],
        )
        self.assertEqual(len(scoped["documentChanges"][0]["edits"]), 3)
        self.assertIsNone(
            request("textDocument/rename", {**alias_at, "newName": "score"})
        )
        self.assertIsNone(
            request(
                "textDocument/rename",
                {
                    **alias_at,
                    "newName": "calculate",
                    "textDocument": {"uri": consumer, "version": 0},
                },
            )
        )
        if profile == "direct":
            values = CONSUMER.replace(
                b"compute(1) + compute(2)",
                b"\n    compute(1) + compute(2) + compute(4)",
            )
            change(consumer, values, 2)
            publication(consumer, 2)
            delta = request(
                "textDocument/semanticTokens/full/delta",
                {**document, "previousResultId": before["resultId"]},
            )
            data = before["data"].copy()
            for edit in reversed(delta["edits"]):
                offset = edit["start"]
                data[offset : offset + edit["deleteCount"]] = edit.get("data", [])
            self.assertEqual(
                data, request("textDocument/semanticTokens/full", document)["data"]
            )
            self.assertEqual(len(data), 35)
            self.assertEqual(len(request("textDocument/foldingRange", document)), 1)
            caret = position(consumer, values, values.index(b"main()"))["position"]
            self.assertIn(
                "parent",
                request(
                    "textDocument/selectionRange", {**document, "positions": [caret]}
                )[0],
            )
            self.assertIsNone(request("shutdown", {}))
            client.send("exit")
            self.assertEqual(client.proc.wait(timeout=30), 0)
            return
        values = CONSUMER.replace(
            b"compute(1) + compute(2)", b"\n    let cb = compute;\n    cb(1) + cb(2)"
        )
        change(consumer, values, 2)
        publication(consumer, 2)
        use = position(consumer, values, values.index(b"cb(1)"))
        self.assertEqual(request("textDocument/definition", use), target)
        self.assertIsNone(request("textDocument/prepareRename", use))
        self.assertEqual(
            len(
                request(
                    "textDocument/references",
                    {**use, "context": {"includeDeclaration": True}},
                )
            ),
            5,
        )
        item = request("textDocument/prepareCallHierarchy", use)[0]
        self.assertEqual(
            len(
                request("callHierarchy/incomingCalls", {"item": item})[0]["fromRanges"]
            ),
            2,
        )
        delta = request(
            "textDocument/semanticTokens/full/delta",
            {**document, "previousResultId": before["resultId"]},
        )
        data = before["data"].copy()
        for edit in reversed(delta["edits"]):
            offset = edit["start"]
            data[offset : offset + edit["deleteCount"]] = edit.get("data", [])
        self.assertEqual(
            data, request("textDocument/semanticTokens/full", document)["data"]
        )
        self.assertEqual(len(data), 35)
        self.assertEqual(len(request("textDocument/foldingRange", document)), 1)
        self.assertEqual(
            len(
                request(
                    "textDocument/selectionRange",
                    {**document, "positions": [use["position"]]},
                )
            ),
            1,
        )
        self.assertIsNone(request("shutdown", {}))
        client.send("exit")
        self.assertEqual(client.proc.wait(timeout=30), 0)


if __name__ == "__main__":
    unittest.main()
