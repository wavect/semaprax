"""Bounded workspace-symbol progress over open and authenticated sources."""

import os
from pathlib import Path
import shutil
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from session import Document, Server
from test_relations import node


def open_document(count):
    source = bytearray("// 🐝\n".encode())
    outline = []
    for i in range(count):
        start = len(source)
        name = f"open{i:04d}"
        source.extend(f"fn {name}() {{}}\n".encode())
        outline.append(node(f"open.{i}", name, start, len(source) - 1, start + 3))
    doc = Document(bytes(source), 1, None, 1)
    doc.outline = outline
    return doc


def row(i):
    return dict(
        name=f"closed{i:04d}",
        kind=12,
        location=dict(
            uri="file:///a.spx",
            range=dict(start=dict(line=i, character=0), end=dict(line=i, character=5)),
        ),
    )


class Symbols(unittest.TestCase):
    def setUp(self):
        self.server = Server(SimpleNamespace())
        self.server.phase = "ready"
        self.server.docs = {"file:///z.spx": open_document(180)}
        snapshot = SimpleNamespace(
            sources={"file:///a.spx": b"closed"}, status="verified"
        )
        snapshot.agrees = lambda docs: True
        snapshot.search = lambda query, encoding, *, limit=256: [
            row(i) for i in range(180)
        ][:limit]
        self.snapshot = snapshot
        self.server.project = SimpleNamespace(read=lambda server: snapshot)

    def request(self, token="progress"):
        return self.server.dispatch(
            dict(
                jsonrpc="2.0",
                id=7,
                method="workspace/symbol",
                params=dict(query="", partialResultToken=token),
            )
        )

    def test_streams_all_in_order_with_no_duplicates_for_both_encodings(self):
        for encoding in ("utf-8", "utf-16"):
            self.server.encoding = encoding
            packets = self.request()
            self.assertEqual(packets[-1]["result"], [])
            symbols = [
                item for packet in packets[:-1] for item in packet["params"]["value"]
            ]
            self.assertEqual(len(symbols), 360)
            self.assertEqual(
                len({(r["location"]["uri"], r["name"]) for r in symbols}), 360
            )
            self.assertEqual(
                [r["name"] for r in symbols[:180]],
                [f"closed{i:04d}" for i in range(180)],
            )
            self.assertEqual(
                [r["name"] for r in symbols[180:]], [f"open{i:04d}" for i in range(180)]
            )
            self.assertTrue(
                all(packet["params"]["token"] == "progress" for packet in packets[:-1])
            )
            ordinary = self.server.dispatch(
                dict(
                    jsonrpc="2.0",
                    id=8,
                    method="workspace/symbol",
                    params=dict(query=""),
                )
            )
            self.assertEqual(len(ordinary["result"]), 256)

    def test_stale_bad_token_and_budget_never_return_progress(self):
        for token in (None, True, 2**31, [], "x" * 257):
            with self.subTest(token=token), self.assertRaises(ValueError):
                self.request(token)
        self.snapshot.agrees = lambda docs: False
        self.assertEqual(self.request()["error"]["code"], -32801)
        self.snapshot.agrees = lambda docs: True
        self.server.project.read = lambda server: None
        self.assertEqual(self.request()["error"]["code"], -32801)
        self.server.project.read = lambda server: self.snapshot
        with patch("wire.MAX_BODY", 200):
            with self.assertRaises(ValueError):
                self.request()
        self.snapshot.search = lambda query, encoding, *, limit: [
            row(i) for i in range(limit)
        ]
        with self.assertRaises(ValueError):
            self.request()

    def test_project_member_not_duplicated_and_corrupt_outline_refused(self):
        self.server.docs["file:///a.spx"] = open_document(1)
        packets = self.request()
        symbols = [
            item for packet in packets[:-1] for item in packet["params"]["value"]
        ]
        self.assertEqual(len(symbols), 360)
        self.server.docs["file:///z.spx"].outline[0]["name_start"] += 1
        with self.assertRaises(ValueError):
            self.request()


@unittest.skipUnless(os.environ.get("SPX"), "SPX required")
class LiveSymbols(unittest.TestCase):
    def test_project_stream_over_stdio_with_unsaved_standalone(self):
        from test_live import Client

        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            sample = Path(__file__).resolve().parents[2] / "examples/calculator-project"
            shutil.copytree(sample / "src", root / "src")
            manifest = root / "semaprax.toml"
            shutil.copyfile(sample / "semaprax.toml", manifest)
            scratch = root / "scratch"
            scratch.mkdir()
            # Keep each verified project within its 256-function admission cap.
            # The open buffer is a separate, unsaved standalone module.
            app, core = root / "extra.spx", root / "src/core.spx"
            expected = []

            def extend(path, prefix):
                source = (
                    path.read_text()
                    if path.exists()
                    else 'module probe;\n\n@id("app.main")\nfn main() -> i64\n{\n    0\n}\n'
                )
                for i in range(130):
                    name = f"probe_{prefix}{i}"
                    source += f'\n@id("calculator.{name}")\n'
                    expected.append((path.as_uri(), name, source.count("\n")))
                    source += f"fn {name}() -> i64\n{{\n    {i}\n}}\n"
                return source

            overlay = extend(app, "open")
            core.write_text(extend(core, "closed"))
            client = Client(
                Path(os.environ["SPX"]),
                scratch,
                project=manifest,
                project_flags=("--project-session",),
            )
            try:
                client.send("initialize", {"capabilities": {}}, 1)
                self.assertIn("result", client.receive())
                client.send("initialized", {})
                client.send(
                    "textDocument/didOpen",
                    {
                        "textDocument": {
                            "uri": app.as_uri(),
                            "version": 1,
                            "text": overlay,
                        }
                    },
                )
                self.assertEqual(client.receive()["params"]["diagnostics"], [])
                client.send(
                    "workspace/symbol", {"query": "probe_", "partialResultToken": 0}, 2
                )
                found = []
                for size in (64, 64, 64, 64, 4):
                    packet = client.receive()
                    self.assertEqual(
                        packet.get("method"), "$/progress", str(packet)[:200]
                    )
                    self.assertEqual(packet["params"]["token"], 0)
                    rows = packet["params"]["value"]
                    self.assertEqual(len(rows), size)
                    for row in rows:
                        location = row["location"]
                        start = location["range"]["start"]
                        self.assertEqual(start["character"], 3)
                        found.append((location["uri"], row["name"], start["line"]))
                self.assertEqual(found, expected)
                self.assertEqual(client.receive(), dict(jsonrpc="2.0", id=2, result=[]))
                self.assertFalse(app.exists())
            finally:
                client.close()
