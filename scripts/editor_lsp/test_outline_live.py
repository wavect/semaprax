"""Opt-in real-compiler outline navigation over LSP stdio."""

import os
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).parent))
from test_live import Client
from positions import Index

SOURCE = """module outline;
// 😀 Point in a comment is not a declaration
@id("outline.record") record Point {
    // field comment
    @id("outline.x") x: i64,
}
@id("outline.choice") variant Choice {
    @id("outline.some") Some { @id("outline.value") value: i64, },
    @id("outline.none") None,
}
@id("outline.class") class Boxed {
    @id("outline.field") value: i64,
    @id("outline.get") fn get(self: Boxed) -> i64 { self.value }
}
@id("outline.resource") resource Token { @id("outline.drop") drop trivial; }
@id("outline.protocol") protocol Readable { @id("outline.read") fn read(self: Self) -> i64; }
@id("outline.generic") fn identity<T>(value: T) -> T { value }
@id("main") fn main() -> i64 { 0 }
""".encode()


@unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
class OutlineLiveTests(unittest.TestCase):
    def test_outline_navigation(self):
        compiler = Path(os.environ["SPX"]).resolve()
        with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR")) as temp:
            root = Path(temp)
            scratch = root / "scratch"
            scratch.mkdir()
            path = root / "unsaved.spx"
            uri = path.as_uri()
            for encoding in ("utf-16", "utf-8"):
                for hierarchical in (False, True):
                    with self.subTest(encoding=encoding, hierarchical=hierarchical):
                        client = Client(compiler, scratch)
                        try:
                            self.exercise(client, uri, encoding, hierarchical)
                        finally:
                            client.close()
                        self.assertFalse(path.exists())

    def exercise(self, client, uri, encoding, hierarchical):
        ident = 0

        def request(method, params):
            nonlocal ident
            ident += 1
            client.send(method, params, ident)
            message = client.receive()
            self.assertEqual(message.get("id"), ident)
            self.assertNotIn("error", message)
            return message["result"]

        capabilities = {
            "general": {"positionEncodings": [encoding]},
            "textDocument": {
                "documentSymbol": {"hierarchicalDocumentSymbolSupport": hierarchical},
                "foldingRange": {"rangeLimit": 1},
            },
        }
        result = request("initialize", {"capabilities": capabilities})
        self.assertEqual(result["capabilities"]["positionEncoding"], encoding)
        client.send("initialized", {})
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
        document = {"textDocument": {"uri": uri}}
        symbols = request("textDocument/documentSymbol", document)
        index = Index(SOURCE, encoding)
        name_start = SOURCE.index(b"record Point") + len(b"record ")
        name_range = index.range(name_start, name_start + len(b"Point"))
        if hierarchical:
            point = next(row for row in symbols if row["name"] == "Point")
            self.assertEqual(point["detail"], "outline.record")
            self.assertEqual(point["selectionRange"], name_range)
            self.assertEqual(point["children"][0]["name"], "x")
            choice = next(row for row in symbols if row["name"] == "Choice")
            some = next(row for row in choice["children"] if row["name"] == "Some")
            self.assertEqual(some["children"][0]["name"], "value")
        else:
            point = next(row for row in symbols if row["name"] == "Point")
            self.assertEqual(point["location"], {"uri": uri, "range": name_range})
            field = next(row for row in symbols if row["name"] == "x")
            self.assertEqual(field["containerName"], "Point")
        for name in (
            "Point",
            "Choice",
            "Boxed",
            "Token",
            "Readable",
            "identity",
            "main",
        ):
            self.assertTrue(any(row["name"] == name for row in symbols), name)

        at_name = {**document, "position": index.position(name_start + 1)}
        hover = request("textDocument/hover", at_name)
        self.assertIn("outline.record", hover["contents"]["value"])
        self.assertEqual(
            request("textDocument/definition", at_name),
            {"uri": uri, "range": name_range},
        )
        comment_name = SOURCE.index(b"Point in a comment")
        comment = {**document, "position": index.position(comment_name)}
        self.assertIsNone(request("textDocument/hover", comment))
        self.assertIsNone(request("textDocument/definition", comment))
        x = SOURCE.index(b"x: i64")
        selected = request(
            "textDocument/selectionRange",
            {**document, "positions": [index.position(x)]},
        )
        self.assertEqual(selected[0]["range"], index.range(x, x + 1))
        self.assertIn("parent", selected[0])
        folds = request("textDocument/foldingRange", document)
        self.assertEqual(len(folds), 1)
        self.assertLess(folds[0]["startLine"], folds[0]["endLine"])

        client.send(
            "textDocument/didChange",
            {
                "textDocument": {"uri": uri, "version": 2},
                "contentChanges": [{"text": "module bad; fn main() -> i64 { 0 }"}],
            },
        )
        self.assertEqual(client.receive()["method"], "textDocument/publishDiagnostics")
        self.assertEqual(request("textDocument/documentSymbol", document), [])
        self.assertIsNone(
            request(
                "textDocument/hover",
                {**document, "position": {"line": 0, "character": 0}},
            )
        )
        self.assertEqual(request("textDocument/foldingRange", document), [])
        self.assertIsNone(request("shutdown", {}))
        client.send("exit")
        self.assertEqual(client.proc.wait(timeout=30), 0)


if __name__ == "__main__":
    unittest.main()
