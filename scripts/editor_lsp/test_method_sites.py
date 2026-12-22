"""Receiver-specific navigation and guarded rename over standalone buffers."""

from copy import deepcopy
import os
from pathlib import Path
import tempfile
import unittest

import navigation
from positions import Index
from test_live import Client

SOURCE = """module demo;
@id("base") class Base {
    @id("base.value") value: i64,
    @id("base.get") fn get(self: Base) -> i64 { self.value }
}
@id("child") class Child : Base {
    @id("child.extra") extra: i64,
    @id("child.get") fn get(self: Child) -> i64 { super.get() + self.extra }
}
@id("other") class Other {
    @id("other.count") count: i64,
    @id("other.get") fn get(self: Other) -> i64 { self.count }
}
@id("app.😀") fn main() -> i64 { let a = Child { value: 1, extra: 2 }; let b = Other { count: 3 }; a.get() + b.get() + b.get() }
""".replace("\n", "\r\n").encode()


class MethodSites(unittest.TestCase):
    def test_owner_shape_and_span_must_match_the_outline(self):
        source = b"class A { fn get() { self.get() } }"
        start = source.index(b"get")
        call = source.rindex(b"get")
        method = {
            "id": "A.get",
            "kind": "method",
            "name": "get",
            "start": source.index(b"fn"),
            "end": source.index(b"}") + 1,
            "name_start": start,
            "name_end": start + 3,
            "children": [],
        }
        outline = [
            {
                "id": "A",
                "kind": "class",
                "start": 0,
                "end": len(source),
                "children": [method],
            }
        ]
        report = {
            "functions": [
                {
                    "id": "A.get",
                    "name": "get",
                    "owner": "A",
                    "renamable": True,
                    "start": start,
                    "end": start + 3,
                }
            ],
            "calls": [
                {"caller": "A.get", "target": "A.get", "start": call, "end": call + 3}
            ],
        }

        def checked(data):
            return navigation.checked_functions(source, Index(source), data, outline)

        self.assertEqual(checked(report), {"A.get": method})
        for change in ({"owner": "B"}, {"owner": None}, {"renamable": 1}, {"extra": 0}):
            bad = deepcopy(report)
            bad["functions"][0].update(change)
            with self.assertRaises(ValueError):
                checked(bad)
        bad = deepcopy(report)
        del bad["functions"][0]["owner"]
        del bad["functions"][0]["renamable"]
        with self.assertRaises(ValueError):
            checked(bad)
        method["end"] = call
        with self.assertRaises(ValueError):
            checked(report)

    @unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
    def test_checked_methods_over_stdio(self):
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

        capabilities = {
            "general": {"positionEncodings": [encoding]},
            "workspace": {"workspaceEdit": {"documentChanges": True}},
        }
        result = request("initialize", capabilities=capabilities)
        self.assertEqual(result["capabilities"]["positionEncoding"], encoding)
        client.send("initialized", {})
        client.send(
            "textDocument/didOpen",
            {
                "textDocument": {
                    "uri": uri,
                    "languageId": "semaprax",
                    "version": 7,
                    "text": SOURCE.decode(),
                }
            },
        )
        publication = client.receive()
        self.assertEqual(publication["params"]["diagnostics"], [])
        index = Index(SOURCE, encoding)

        def at(offset):
            return {"textDocument": {"uri": uri}, "position": index.position(offset)}

        decl = SOURCE.index(b"get(self: Other)")
        call = SOURCE.index(b"b.get()") + 2
        second = SOURCE.rindex(b"b.get()") + 2
        selected = at(call)
        definition = request("textDocument/definition", **selected)
        self.assertEqual(definition, {"uri": uri, "range": index.range(decl, decl + 3)})
        hover = request("textDocument/hover", **selected)["contents"]["value"]
        self.assertIn("other.get", hover)
        self.assertIn("Owner: other", hover)
        references = request(
            "textDocument/references", **selected, context={"includeDeclaration": True}
        )
        ranges = [index.range(n, n + 3) for n in (decl, call, second)]
        self.assertEqual([row["range"] for row in references], ranges)
        (item,) = request("textDocument/prepareCallHierarchy", **selected)
        self.assertEqual(item["kind"], 6)
        self.assertEqual(item["data"]["id"], "other.get")
        (incoming,) = request("callHierarchy/incomingCalls", item=item)
        self.assertEqual(incoming["fromRanges"], ranges[1:])
        self.assertEqual(incoming["from"]["name"], "main")
        prepared = request("textDocument/prepareRename", **selected)
        self.assertEqual(prepared["range"], ranges[1])
        edit = request("textDocument/rename", **selected, newName="read_count")
        (change,) = edit["documentChanges"]
        self.assertEqual(change["textDocument"], {"uri": uri, "version": 7})
        self.assertEqual([row["range"] for row in change["edits"]], ranges)
        self.assertTrue(all(row["newText"] == "read_count" for row in change["edits"]))
        for offset in (SOURCE.index(b"super.get") + 6, SOURCE.index(b"a.get") + 2):
            self.assertIsNone(request("textDocument/prepareRename", **at(offset)))
            self.assertIsNone(
                request("textDocument/rename", **at(offset), newName="read_count")
            )
        field = SOURCE.index(b"count: i64")
        self.assertEqual(
            request("textDocument/definition", **at(field))["range"],
            index.range(field, field + 5),
        )
        request("shutdown")
        client.send("exit")
        self.assertEqual(client.proc.wait(timeout=10), 0)
