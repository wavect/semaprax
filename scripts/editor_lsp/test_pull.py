"""Negotiation, cancellation of stale evidence and real compiler pulls."""

from io import BytesIO
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

import wire
from session import Server
from test_live import Client, SOURCE
from test_call_context import PROVIDER, CONSUMER

CAPS = dict(textDocument=dict(diagnostic={}))
URI = "untitled:pull"


class Pull(unittest.TestCase):
    def setUp(self):
        self.worker = Mock(closed=False)
        self.worker.check.return_value = []
        self.server = Server(self.worker)
        self.server.initialize(dict(capabilities=CAPS))
        self.server.dispatch(dict(method="initialized"))
        for uri in ["file:///z", "file:///a"]:
            self.server.sync(
                "textDocument/didOpen",
                dict(textDocument=dict(uri=uri, version=1, text="x")),
            )

    def workspace(self, rows, **kw):
        return self.server.dispatch(
            dict(
                method="workspace/diagnostic",
                id=2,
                params=dict(previousResultIds=rows, **kw),
            )
        )

    def test_order_and_whole_packet_limits(self):
        rows = self.workspace([])[0]["result"]["items"]
        self.assertEqual([x["uri"] for x in rows], ["file:///a", "file:///z"])
        old = [dict(uri=r["uri"], value=r["resultId"]) for r in rows]
        self.assertEqual(len(set(x["value"] for x in old)), 2)
        self.assertEqual(
            [r["kind"] for r in self.workspace(old)[0]["result"]["items"]],
            ["unchanged"] * 2,
        )
        packets = self.workspace([], partialResultToken=0)
        self.assertEqual(len(packets), 3)
        self.assertEqual(self.worker.check.call_count, 2)
        with patch.object(wire, "MAX_BODY", len(wire.compact(packets[0]))):
            self.server.docs["file:///z"].publication["params"]["diagnostics"] = [
                {"message": "x" * 1024}
            ]
            with self.assertRaises(ValueError):
                self.workspace([], partialResultToken=0)

    def test_malformed(self):
        row = dict(uri=URI, value="x")
        for rows in [
            None,
            {},
            [row, row],
            [row] * 17,
            [{}],
            [dict(row, value=3)],
            [dict(row, value="s" * 257)],
        ]:
            with self.assertRaises(ValueError):
                self.workspace(rows)
        for token in [True, None, {}, 2**31, "x" * 257]:
            with self.assertRaises(ValueError):
                self.workspace([], partialResultToken=token)
        for packet in [
            dict(id="alien", result=None),
            dict(id="match", result=0),
            dict(id="match", error={}),
        ]:
            with self.assertRaises(ValueError):
                wire.read(BytesIO(wire.frame(dict(jsonrpc="2.0", **packet))), "match")

    def test_compact_needs_pull_without_edit_authority(self):
        for caps, profile in [
            ({}, "compact"),
            (CAPS, False),
            (
                dict(CAPS, workspace=dict(workspaceEdit=dict(documentChanges=True))),
                "compact",
            ),
        ]:
            with self.assertRaises(ValueError):
                Server(self.worker).initialize(
                    dict(
                        capabilities=caps,
                        initializationOptions=dict(semapraxDiagnosticProfile=profile),
                    )
                )

    def test_push_client(self):
        server = Server(self.worker)
        self.assertNotIn("diagnosticProvider", server.initialize({})["capabilities"])
        server.dispatch(dict(method="initialized"))
        self.assertEqual(
            server.dispatch(dict(method="workspace/diagnostic", id=1))["error"]["code"],
            -32601,
        )


@unittest.skipUnless(os.environ.get("SPX"), "SPX required")
class Live(unittest.TestCase):
    def start(self, encoding, group=None, **options):
        root = tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"])
        self.addCleanup(root.cleanup)
        self.client = Client(Path(os.environ["SPX"]).resolve(), root.name)
        self.addCleanup(self.client.close)
        self.mid = 0
        caps = dict(
            CAPS,
            general=dict(positionEncodings=[encoding]),
            workspace=dict(diagnostics=dict(refreshSupport=True)),
        )
        init = self.ask(
            "initialize",
            capabilities=caps,
            initializationOptions=dict(semapraxModules=group) if group else options,
        )
        self.assertEqual(
            init["capabilities"]["diagnosticProvider"],
            dict(interFileDependencies=bool(group), workspaceDiagnostics=True),
        )
        self.client.send("initialized", {})

    def ask(self, method, **params):
        self.mid += 1
        self.client.send(method, params, self.mid)
        data = self.client.receive()
        self.assertEqual(data["id"], self.mid, data)
        return data["result"]

    def open(self, uri, text):
        self.client.send(
            "textDocument/didOpen",
            dict(textDocument=dict(uri=uri, version=1, text=text.decode())),
        )

    def change(self, uri, version, text):
        self.client.send(
            "textDocument/didChange",
            dict(
                textDocument=dict(uri=uri, version=version),
                contentChanges=[dict(text=text.decode())],
            ),
        )

    def pull(self, uri, **params):
        return self.ask("textDocument/diagnostic", textDocument=dict(uri=uri), **params)

    def end(self):
        self.assertIsNone(self.ask("shutdown"))
        self.client.send("exit")
        self.assertEqual(self.client.proc.wait(timeout=10), 0)
        self.client.close()

    def test_compact(self):
        broken = SOURCE.replace(b"1i64", b"missing")
        self.start("utf-8")
        self.open(URI, broken)
        full = self.pull(URI)["items"][0]
        self.assertIn("data", full)
        self.end()
        self.start("utf-8", semapraxDiagnosticProfile="compact")
        self.open(URI, broken)
        current = self.pull(URI)
        self.assertEqual(
            current["items"], [{k: full[k] for k in ("range", "severity", "message")}]
        )
        self.assertEqual(
            self.ask("workspace/diagnostic", previousResultIds=[])["items"][0]["items"],
            current["items"],
        )
        self.assertEqual(
            self.pull(URI, previousResultId=current["resultId"])["kind"], "unchanged"
        )
        self.change(URI, 2, SOURCE.replace(b"1i64", b"1"))
        self.assertEqual(
            self.pull(URI, previousResultId=current["resultId"])["items"], []
        )
        self.end()

    def test_pull_and_repair(self):
        for encoding in ("utf-16", "utf-8"):
            with self.subTest(encoding=encoding):
                self.start(encoding)
                src = SOURCE.replace(b"1i64", b"missing")
                self.open(URI, src)
                bad = self.pull(URI)
                self.assertTrue(bad["items"])
                old = bad["resultId"]
                self.assertEqual(
                    self.pull(URI, previousResultId=old),
                    dict(kind="unchanged", resultId=old),
                )
                rows = [dict(uri=URI, value=old)]
                self.client.send(
                    "workspace/diagnostic",
                    dict(previousResultIds=rows, partialResultToken="p"),
                    90,
                )
                progress = self.client.receive()
                self.assertEqual(progress["method"], "$/progress")
                self.assertEqual(
                    progress["params"],
                    dict(
                        token="p",
                        value=dict(
                            items=[
                                dict(uri=URI, version=1, kind="unchanged", resultId=old)
                            ]
                        ),
                    ),
                )
                self.assertEqual(self.client.receive()["result"], dict(items=[]))
                self.client.send(
                    "textDocument/didChange",
                    dict(textDocument=dict(uri=URI, version=2), contentChanges=[]),
                )
                self.assertEqual(self.client.receive()["method"], "window/logMessage")
                self.client.send(
                    "textDocument/diagnostic", dict(textDocument=dict(uri=URI)), 91
                )
                self.assertEqual(self.client.receive()["error"]["code"], -32801)
                self.assertEqual(
                    self.ask("workspace/diagnostic", previousResultIds=rows)["items"],
                    [dict(uri=URI, version=2, kind="full", items=[])],
                )
                self.change(URI, 3, SOURCE.replace(b"1i64", b"1"))
                good = self.pull(URI, previousResultId=old)
                self.assertFalse(good["items"])
                self.assertNotEqual(good["resultId"], old)
                self.client.send(
                    "textDocument/didClose", dict(textDocument=dict(uri=URI))
                )
                self.assertEqual(
                    self.ask("workspace/diagnostic", previousResultIds=rows)["items"],
                    [dict(uri=URI, version=None, kind="full", items=[])],
                )
                self.open(URI, src)
                self.assertNotEqual(
                    self.pull(URI, previousResultId=old)["resultId"], old
                )
                self.end()

    def test_group_refresh_and_coalescing(self):
        a, b = "untitled:a", "untitled:b"
        self.start("utf-16", [a, b])
        self.open(a, PROVIDER)
        first = self.client.receive()
        self.assertEqual(first["method"], "workspace/diagnostic/refresh")
        self.open(b, CONSUMER)
        good = self.pull(b)
        self.assertEqual(good["items"], [])
        self.change(a, 2, PROVIDER.replace(b"left + right", b"left - right"))
        new = self.pull(b, previousResultId=good["resultId"])
        self.assertEqual(new["items"], [])
        self.assertNotEqual(new["resultId"], good["resultId"])
        self.client.proc.stdin.write(
            wire.frame(dict(jsonrpc="2.0", id=first["id"], result=None))
        )
        second = self.client.receive()
        self.assertNotEqual(first["id"], second["id"])
        self.assertEqual(second["method"], first["method"])
        self.client.send("textDocument/didClose", dict(textDocument=dict(uri=a)))
        self.assertEqual(self.pull(b)["items"][0]["code"], "modules-incomplete")
        self.open(a, PROVIDER)
        self.assertFalse(self.pull(b)["items"])
        self.end()
