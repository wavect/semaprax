"""Standalone local rename validates the compiler receipt before editing."""

import os
from pathlib import Path
import subprocess
import tempfile
import json
import unittest
from unittest.mock import patch

import navigation
from positions import Index
from projection import digest
from test_live import Client


class LocalRenameTests(unittest.TestCase):
    @unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
    def test_contract_uses_and_string_literal(self):
        source = (
            b'module demo;\n@id("demo.text") fn text() -> string { "x" }\n'
            b'@id("demo.identity") fn identity(x: i64) -> i64\n'
            b"    requires x >= 0\n    ensures result == x\n{ x }\n"
            b'@id("demo.main") fn main() -> i64 { identity(2) }\n'
        )
        offset = source.index(b"x >=")
        result = subprocess.run(
            [os.environ["SPX"], "editor-buffer", "local-rename", str(offset), "count"],
            input=source,
            capture_output=True,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)["projection"]
        self.assertEqual(len(report["edits"]), 4)
        expected = source[: source.index(b"x:")] + source[
            source.index(b"x:") :
        ].replace(b"x", b"count")
        self.assertEqual(report["candidate_sha256"], digest(expected))

    def test_prepare_and_rename(self):
        source = b"fn f(x: i64) -> i64 { x }"
        first, last = source.index(b"x"), source.rindex(b"x")
        candidate = source.replace(b"x", b"count")

        def project(_compiler, _scratch, _source, op, *args):
            self.assertEqual(op, "local-rename")
            replacement = args[1] if len(args) == 2 else None
            return {
                "target": "f.param.0",
                "name": "x",
                "replacement": replacement,
                "edits": [
                    {"start": first, "end": first + 1},
                    {"start": last, "end": last + 1},
                ],
                "candidate_sha256": digest(candidate) if replacement else None,
            }

        with patch.object(navigation, "_project", side_effect=project):
            index = Index(source)
            params = {"position": index.position(last)}
            prepare = navigation._local_rename(
                None,
                None,
                source,
                index,
                "file:///f.spx",
                4,
                "textDocument/prepareRename",
                params,
            )
            self.assertEqual(prepare["placeholder"], "x")
            params["newName"] = "count"
            result = navigation._local_rename(
                None,
                None,
                source,
                index,
                "file:///f.spx",
                4,
                "textDocument/rename",
                params,
            )
            change = result["documentChanges"][0]
            self.assertEqual(change["textDocument"]["version"], 4)
            self.assertEqual(len(change["edits"]), 2)

    def test_rejects_bad_hash(self):
        source = b"x"
        receipt = {
            "target": "id",
            "name": "x",
            "replacement": "y",
            "edits": [{"start": 0, "end": 1}],
            "candidate_sha256": "bad",
        }
        with patch.object(navigation, "_project", return_value=receipt):
            with self.assertRaises(ValueError):
                navigation._local_rename(
                    None,
                    None,
                    source,
                    Index(source),
                    "file:///f",
                    1,
                    "textDocument/rename",
                    {"position": {"line": 0, "character": 0}, "newName": "y"},
                )

    def test_unicode_positions_and_forged_receipts(self):
        source = "module demo; // 😀\nfn f(x: i64) -> i64 { x }".encode()
        first, last = source.index(b"x:"), source.rindex(b"x")
        rows = [{"start": first, "end": first + 1}, {"start": last, "end": last + 1}]
        receipt = {
            "target": "f.param.0",
            "name": "x",
            "replacement": "count",
            "edits": rows,
            "candidate_sha256": digest(source.replace(b"x", b"count")),
        }
        for encoding in ("utf-8", "utf-16", "utf-32"):
            index = Index(source, encoding)
            params = {"position": index.position(last), "newName": "count"}
            with (
                self.subTest(encoding=encoding),
                patch.object(navigation, "_project", return_value=receipt),
            ):
                change = navigation._local_rename(
                    None,
                    None,
                    source,
                    index,
                    "file:///f",
                    9,
                    "textDocument/rename",
                    params,
                )["documentChanges"][0]
                self.assertEqual(
                    change["edits"][0]["range"], index.range(first, first + 1)
                )
                self.assertEqual(
                    change["edits"][1]["range"], index.range(last, last + 1)
                )
            for bad_rows in (
                [rows[1], rows[0]],
                [rows[0], rows[0]],
                [{"start": True, "end": 2}],
            ):
                with patch.object(
                    navigation, "_project", return_value=dict(receipt, edits=bad_rows)
                ):
                    with self.assertRaises(ValueError):
                        navigation._local_rename(
                            None,
                            None,
                            source,
                            index,
                            "file:///f",
                            9,
                            "textDocument/rename",
                            params,
                        )

    @unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
    def test_live_lsp_local_binding_versions_and_scope(self):
        source = (
            b"module demo; // x and y stay in this comment\n"
            b'@id("demo.first") fn first(x: i64) -> i64 { let y = x + 1; y + x }\n'
            b'@id("demo.second") fn second(x: i64) -> i64 { let y = x + 2; y }\n'
            b'@id("demo.main") fn main() -> i64 { first(1) + second(2) }\n'
        )
        with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR")) as temp:
            scratch = Path(temp) / "scratch"
            scratch.mkdir()
            uri = (Path(temp) / "unsaved.spx").as_uri()
            for encoding in ("utf-8", "utf-16", "utf-32"):
                with self.subTest(encoding=encoding):
                    client = Client(Path(os.environ["SPX"]).resolve(), scratch)
                    try:
                        client.send(
                            "initialize",
                            {
                                "capabilities": {
                                    "general": {"positionEncodings": [encoding]},
                                    "workspace": {
                                        "workspaceEdit": {"documentChanges": True}
                                    },
                                    "textDocument": {
                                        "rename": {"prepareSupport": True}
                                    },
                                }
                            },
                            1,
                        )
                        self.assertIn("result", client.receive())
                        client.send("initialized", {})
                        client.send(
                            "textDocument/didOpen",
                            {
                                "textDocument": {
                                    "uri": uri,
                                    "version": 4,
                                    "text": source.decode(),
                                }
                            },
                        )
                        self.assertEqual(client.receive()["params"]["version"], 4)
                        index = Index(source, encoding)
                        serial = 1

                        def request(method, offset, version=4, new=None):
                            nonlocal serial
                            serial += 1
                            params = {
                                "textDocument": {"uri": uri, "version": version},
                                "position": index.position(offset),
                            }
                            if new is not None:
                                params["newName"] = new
                            client.send(method, params, serial)
                            response = client.receive()
                            self.assertEqual(response["id"], serial)
                            self.assertNotIn("error", response)
                            return response["result"]

                        first = source.index(b"fn first(")
                        param = source.index(b"x:", first)
                        local = source.index(b"y =", first)
                        self.assertEqual(
                            request("textDocument/prepareRename", param)["placeholder"],
                            "x",
                        )
                        self.assertEqual(
                            request("textDocument/prepareRename", local)["placeholder"],
                            "y",
                        )
                        for offset, replacement, expected in (
                            (
                                param,
                                "value",
                                source.replace(
                                    b"fn first(x: i64) -> i64 { let y = x + 1; y + x }",
                                    b"fn first(value: i64) -> i64 { let y = value + 1; y + value }",
                                ),
                            ),
                            (
                                local,
                                "total",
                                source.replace(
                                    b"let y = x + 1; y + x",
                                    b"let total = x + 1; total + x",
                                ),
                            ),
                        ):
                            edit = request(
                                "textDocument/rename", offset, new=replacement
                            )
                            changes = edit["documentChanges"]
                            self.assertEqual(len(changes), 1)
                            self.assertEqual(
                                changes[0]["textDocument"], {"uri": uri, "version": 4}
                            )
                            revised = source
                            for row in reversed(changes[0]["edits"]):
                                a = index.offset(row["range"]["start"])
                                b = index.offset(row["range"]["end"])
                                revised = (
                                    revised[:a] + row["newText"].encode() + revised[b:]
                                )
                            self.assertEqual(revised, expected)
                        for name in ("fn", "two words", "y", "x"):
                            self.assertIsNone(
                                request("textDocument/rename", param, new=name)
                            )
                        self.assertIsNone(
                            request(
                                "textDocument/rename", param, version=3, new="value"
                            )
                        )
                        self.assertIsNone(
                            request("textDocument/prepareRename", param, version=3)
                        )
                        client.send(
                            "textDocument/didChange",
                            {
                                "textDocument": {"uri": uri, "version": 5},
                                "contentChanges": [{"text": source.decode()}],
                            },
                        )
                        self.assertEqual(client.receive()["params"]["version"], 5)
                        self.assertIsNone(
                            request(
                                "textDocument/rename", param, version=4, new="value"
                            )
                        )
                    finally:
                        client.close()

    @unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
    def test_live_checked_rename_and_capture(self):
        source = (
            b'module demo;\n@id("demo.helper") fn helper(x: i64) -> i64 { '
            b'let y = x + 1; y + x }\n@id("demo.main") fn main() -> i64 { helper(2) }\n'
        )
        offset = source.index(b"y =")

        def invoke(name):
            return subprocess.run(
                [os.environ["SPX"], "editor-buffer", "local-rename", str(offset), name],
                input=source,
                capture_output=True,
            )

        result = invoke("z")
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)["projection"]
        self.assertEqual(len(report["edits"]), 2)
        self.assertEqual(invoke("x").returncode, 1)


if __name__ == "__main__":
    unittest.main()
