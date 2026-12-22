"""Drive the installed compiler through a stock standalone LSP connection."""

import os
from pathlib import Path
import tempfile
import unittest

from positions import Index
from test_live import Client

METHODS = """module counts;
@id("other") class Other {
    @id("other.n") n: i64,
    @id("other.add") fn add(self: Other, flag: bool) -> i64 { if flag { self.n } else { 0 } }
}
@id("base") class Base {
    @id("base.x") x: i64,
    @id("base.add") fn add(self: Base, left: i64, right: i64) -> i64 { self.x + left + right }
}
@id("child") class Child : Base {
    @id("child.b") b: i64,
    @id("child.add") fn add(self: Child, left: i64, right: i64) -> i64 { super.add(left, right) + self.b }
}
@id("leaf") class Leaf : Child { @id("leaf.c") c: i64, }
@id("free") fn add(flag: bool) -> i64 { if flag { 1 } else { 0 } }
@id("app.😀") fn main() -> i64 { let c = Leaf { x: 1, b: 2, c: 3 }; c.add(1, | }
"""

VARIANT = """module statuses;
@id("first") variant First { @id("first.ready") Ready, @id("first.retry") Retry, @id("first.wait") Wait, }
@id("pick") fn pick(state: First) -> i64 { 0 }
@id("app.😀") fn main() -> i64 { pick(First::Re|) }
"""


@unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
class CompletionLive(unittest.TestCase):
    def test_standalone_assistance_in_both_position_encodings(self):
        compiler = Path(os.environ["SPX"]).resolve()
        with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR")) as temp:
            path = Path(temp) / "unsaved.spx"
            scratch = Path(temp) / "scratch"
            scratch.mkdir()
            for encoding in ("utf-16", "utf-8"):
                with self.subTest(encoding=encoding):
                    client = Client(compiler, scratch)
                    try:
                        self.exercise(client, path.as_uri(), encoding)
                    finally:
                        client.close()
                    self.assertFalse(path.exists())

    def exercise(self, client, uri, encoding):
        serial = 0

        def request(method, **params):
            nonlocal serial
            serial += 1
            client.send(method, params, serial)
            response = client.receive()
            self.assertEqual(response.get("id"), serial, response)
            self.assertNotIn("error", response)
            return response["result"]

        def update(marked, version):
            left, right = marked.replace("\n", "\r\n").split("|")
            text = left + right
            identifier = dict(uri=uri, version=version)
            if version == 1:
                client.send(
                    "textDocument/didOpen",
                    {
                        "textDocument": dict(
                            identifier, text=text, languageId="semaprax"
                        )
                    },
                )
            else:
                client.send(
                    "textDocument/didChange",
                    {"textDocument": identifier, "contentChanges": [{"text": text}]},
                )
            response = client.receive()
            self.assertEqual(response["method"], "textDocument/publishDiagnostics")
            self.assertEqual(response["params"]["version"], version)
            return {
                "textDocument": identifier,
                "position": Index(text.encode(), encoding).position(len(left.encode())),
            }

        caps = request(
            "initialize", capabilities={"general": {"positionEncodings": [encoding]}}
        )["capabilities"]
        self.assertEqual(caps["positionEncoding"], encoding)
        self.assertEqual(caps["signatureHelpProvider"]["triggerCharacters"], ["(", ","])
        self.assertFalse(caps["completionProvider"]["resolveProvider"])
        client.send("initialized", {})
        complete, signature = "textDocument/completion", "textDocument/signatureHelp"
        at = update(METHODS, 1)
        result = request(signature, **at)
        self.assertEqual(result["activeParameter"], 1)
        self.assertEqual(result["activeSignature"], 0)
        (sig,) = result["signatures"]
        self.assertEqual(sig["label"], "add(left: i64, right: i64) -> i64")
        self.assertEqual(
            sig["parameters"], [{"label": "left: i64"}, {"label": "right: i64"}]
        )
        self.assertEqual(
            sig["documentation"], "child.add\nmethod on leaf, declared by child"
        )
        (item,) = request(complete, **at)
        self.assertEqual(
            item["textEdit"],
            {
                "range": {"start": at["position"], "end": at["position"]},
                "newText": "0)",
            },
        )
        self.assertEqual(item["insertTextFormat"], 1)
        self.assertNotIn("command", item)
        self.assertEqual(request(signature, **at), result)
        self.assertIsNone(
            request(signature, **dict(at, position={"line": 0, "character": 0}))
        )
        self.assertEqual(request(complete, **at), [item])

        parent = update(
            METHODS.replace("c.add(1, |", "c.add(1, 2)").replace(
                "super.add(left, right)", "super.add(left, |)"
            ),
            2,
        )
        self.assertEqual(
            request(signature, **parent)["signatures"][0]["documentation"],
            "base.add\nsuper on child, declared by base",
        )
        self.assertEqual(request(complete, **parent)[0]["textEdit"]["newText"], "0")
        self.assertIsNone(request(signature, **at))
        self.assertEqual(request(complete, **at), [])

        other = update(
            METHODS.replace(
                "Leaf { x: 1, b: 2, c: 3 }; c.add(1, |", "Other { n: 1 }; c.add(|"
            ),
            3,
        )
        self.assertEqual(
            request(signature, **other)["signatures"][0]["label"],
            "add(flag: bool) -> i64",
        )
        self.assertEqual(request(complete, **other)[0]["textEdit"]["newText"], "false)")

        # A dropped incremental update invalidates the last successful cache.
        bad = {"line": 999, "character": 0}
        client.send(
            "textDocument/didChange",
            {
                "textDocument": {"uri": uri, "version": 4},
                "contentChanges": [{"range": {"start": bad, "end": bad}, "text": "x"}],
            },
        )
        self.assertEqual(client.receive()["method"], "window/logMessage")
        client.expect_clear(uri)
        plain = dict(other, textDocument={"uri": uri})
        self.assertEqual(request(complete, **plain), [])
        self.assertIsNone(request(signature, **plain))

        variant = update(VARIANT, 5)
        options = request(complete, **variant)
        self.assertEqual(
            [x["textEdit"]["newText"] for x in options], ["ady {}", "try {}"]
        )
        self.assertEqual(
            [x["label"] for x in options], ["First::Ready {}", "First::Retry {}"]
        )
        self.assertTrue(
            all(x["kind"] == 20 and x["insertTextFormat"] == 1 for x in options)
        )
        self.assertEqual(request(signature, **variant)["activeParameter"], 0)
        fixed = update(VARIANT.replace("Re|", "Ready {}|"), 6)
        self.assertEqual(request(complete, **fixed), [])
        self.assertIsNone(request(signature, **fixed))
        request("shutdown")
        client.send("exit")
        self.assertEqual(client.proc.wait(timeout=10), 0)
