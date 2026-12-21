"""Opt-in real-compiler controls for read-only editor features."""

import os
from pathlib import Path
import tempfile
import unittest

from test_live import Client
import positions

SOURCE = (
    b'module probe;\n@id("probe.union") fn score(x:i64)->i64 {x}\n'
    b'@id("app.main") fn main()->i64 { score(1)+score(2) }\n'
)


@unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
class FeatureTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR"))
        self.root = Path(self.temp.name)
        self.scratch = self.root / "scratch"
        self.scratch.mkdir()
        self.uri = (self.root / "unsaved.spx").as_uri()
        self.client = Client(Path(os.environ["SPX"]).resolve(), self.scratch)
        self.ident = 0

    def tearDown(self):
        self.client.close()
        self.assertFalse((self.root / "unsaved.spx").exists())
        self.temp.cleanup()

    def request(self, method, params):
        self.ident += 1
        self.client.send(method, params, self.ident)
        reply = self.client.receive()
        self.assertEqual(reply.get("id"), self.ident)
        self.assertNotIn("error", reply)
        return reply["result"]

    def initialize(self, rename=True):
        capabilities = {
            "general": {"positionEncodings": ["utf-16"]},
            "textDocument": {"rename": {"prepareSupport": True}},
        }
        if rename:
            capabilities["workspace"] = {"workspaceEdit": {"documentChanges": True}}
        result = self.request("initialize", {"capabilities": capabilities})
        self.assertEqual(
            result["capabilities"].get("positionEncoding", "utf-16"), "utf-16"
        )
        self.client.send("initialized", {})

    def open(self, source=SOURCE):
        self.client.send(
            "textDocument/didOpen",
            {
                "textDocument": {
                    "uri": self.uri,
                    "languageId": "semaprax",
                    "version": 1,
                    "text": source.decode(),
                }
            },
        )
        self.publication(1)

    def publication(self, version):
        message = self.client.receive()
        self.assertEqual(message["method"], "textDocument/publishDiagnostics")
        self.assertEqual(message["params"]["uri"], self.uri)
        self.assertEqual(message["params"]["version"], version)
        return message

    def loc(self, source, start, end):
        return {
            "uri": self.uri,
            "range": positions.Index(source, "utf-16").range(start, end),
        }

    def params(self, source, offset):
        return {
            "textDocument": {"uri": self.uri},
            "position": positions.Index(source, "utf-16").position(offset),
        }

    def verify_navigation(self, source, version):
        names = [i for i in range(len(source)) if source.startswith(b"score", i)]
        self.assertEqual(len(names), 3)
        definition = self.loc(source, names[0], names[0] + 5)
        all_sites = [self.loc(source, i, i + 5) for i in names]
        at_call = self.params(source, names[1] + 1)
        symbols = self.request(
            "textDocument/documentSymbol", {"textDocument": {"uri": self.uri}}
        )
        self.assertIsInstance(symbols, list)
        self.assertEqual({symbol["name"] for symbol in symbols}, {"score", "main"})
        score = next(symbol for symbol in symbols if symbol["name"] == "score")
        self.assertEqual(score["location"], definition)
        hover = self.request("textDocument/hover", at_call)
        self.assertIsInstance(hover, dict)
        contents = hover["contents"]
        self.assertEqual(contents["kind"], "plaintext")
        self.assertIn("probe.union", contents["value"])
        self.assertEqual(self.request("textDocument/definition", at_call), definition)
        refs = dict(at_call, context={"includeDeclaration": True})
        self.assertCountEqual(self.request("textDocument/references", refs), all_sites)
        refs["context"] = {"includeDeclaration": False}
        self.assertCountEqual(
            self.request("textDocument/references", refs), all_sites[1:]
        )
        prepared = self.request("textDocument/prepareRename", at_call)
        expected_range = all_sites[1]["range"]
        if isinstance(prepared, dict) and "range" in prepared:
            self.assertEqual(prepared["range"], expected_range)
            if "placeholder" in prepared:
                self.assertEqual(prepared["placeholder"], "score")
        else:
            self.assertEqual(prepared, expected_range)
        edit = self.request("textDocument/rename", dict(at_call, newName="estimate"))
        self.assertEqual(
            edit["documentChanges"][0]["textDocument"],
            {"uri": self.uri, "version": version},
        )
        self.assertEqual(len(edit["documentChanges"]), 1)
        self.assertCountEqual(
            edit["documentChanges"][0]["edits"],
            [{"range": site["range"], "newText": "estimate"} for site in all_sites],
        )
        self.assertFalse((self.root / "unsaved.spx").exists())

    def unavailable(self, uri, version=None):
        identifier = {"uri": uri}
        if version is not None:
            identifier["version"] = version
        doc = {"textDocument": identifier}
        at = dict(doc, position={"line": 0, "character": 0})
        for method in ("textDocument/documentSymbol", "textDocument/formatting"):
            params = dict(doc)
            if method.endswith("formatting"):
                params["options"] = {"tabSize": 4, "insertSpaces": True}
            self.assertEqual(self.request(method, params), [])
        self.assertEqual(
            self.request(
                "textDocument/references",
                dict(at, context={"includeDeclaration": True}),
            ),
            [],
        )
        for method in (
            "textDocument/hover",
            "textDocument/definition",
            "textDocument/prepareRename",
        ):
            self.assertIsNone(self.request(method, at))
        self.assertIsNone(
            self.request("textDocument/rename", dict(at, newName="other"))
        )

    def test_navigation_rename_format_and_document_states(self):
        self.initialize()
        self.unavailable((self.root / "missing.spx").as_uri())
        self.open()
        self.verify_navigation(SOURCE, 1)
        main_at = self.params(SOURCE, SOURCE.index(b"main()") + 1)
        self.assertIsNone(self.request("textDocument/prepareRename", main_at))
        self.assertIsNone(
            self.request("textDocument/rename", dict(main_at, newName="renamed"))
        )
        edits = self.request(
            "textDocument/formatting",
            {
                "textDocument": {"uri": self.uri},
                "options": {"tabSize": 4, "insertSpaces": True},
            },
        )
        self.assertIsInstance(edits, list)
        self.assertTrue(edits)
        self.assertTrue(all(set(edit) == {"range", "newText"} for edit in edits))
        index = positions.Index(SOURCE, "utf-16")
        spans = [
            (
                index.offset(edit["range"]["start"]),
                index.offset(edit["range"]["end"]),
                edit["newText"].encode(),
            )
            for edit in edits
        ]
        formatted = SOURCE
        for start, end, replacement in sorted(spans, reverse=True):
            formatted = formatted[:start] + replacement + formatted[end:]
        self.assertEqual(
            formatted,
            b'module probe;\n\n@id("probe.union")\n'
            b"fn score(x: i64) -> i64\n{\n    x\n}\n\n"
            b'@id("app.main")\nfn main() -> i64\n{\n'
            b"    score(1) + score(2)\n}\n",
        )
        self.assertFalse((self.root / "unsaved.spx").exists())

        # Stale notifications are ignored, keeping the previous snapshot.
        self.client.send(
            "textDocument/didChange",
            {
                "textDocument": {"uri": self.uri, "version": 1},
                "contentChanges": [{"text": "stale"}],
            },
        )
        self.verify_navigation(SOURCE, 1)
        changed = "// 😀\n".encode() + SOURCE
        self.client.send(
            "textDocument/didChange",
            {
                "textDocument": {"uri": self.uri, "version": 2},
                "contentChanges": [{"text": changed.decode()}],
            },
        )
        self.publication(2)
        self.verify_navigation(changed, 2)
        self.unavailable(self.uri, version=1)

        invalid_range = {
            "start": {"line": 999, "character": 0},
            "end": {"line": 999, "character": 0},
        }
        self.client.send(
            "textDocument/didChange",
            {
                "textDocument": {"uri": self.uri, "version": 3},
                "contentChanges": [{"range": invalid_range, "text": "x"}],
            },
        )
        self.assertEqual(self.client.receive()["method"], "window/logMessage")
        self.client.expect_clear(self.uri)
        self.unavailable(self.uri)
        self.client.send(
            "textDocument/didChange",
            {
                "textDocument": {"uri": self.uri, "version": 4},
                "contentChanges": [{"text": SOURCE.decode()}],
            },
        )
        self.publication(4)
        self.verify_navigation(SOURCE, 4)
        self.client.send(
            "textDocument/didChange",
            {
                "textDocument": {"uri": self.uri, "version": 5},
                "contentChanges": [{"text": "module probe;\nfn"}],
            },
        )
        publication = self.publication(5)
        self.assertTrue(publication["params"]["diagnostics"])
        self.unavailable(self.uri)
        self.client.send(
            "textDocument/didChange",
            {
                "textDocument": {"uri": self.uri, "version": 6},
                "contentChanges": [{"text": SOURCE.decode()}],
            },
        )
        self.publication(6)
        self.verify_navigation(SOURCE, 6)

    def test_missing_document_changes_disables_rename(self):
        self.initialize(rename=False)
        self.open()
        at = self.params(SOURCE, SOURCE.index(b"score(1)") + 1)
        for method, params in (
            ("textDocument/prepareRename", at),
            ("textDocument/rename", dict(at, newName="estimate")),
        ):
            self.ident += 1
            self.client.send(method, params, self.ident)
            reply = self.client.receive()
            self.assertEqual(reply.get("id"), self.ident)
            self.assertEqual(reply["error"]["code"], -32601)


if __name__ == "__main__":
    unittest.main()
