"""Project hierarchy partials preserve all peers and complete call groups."""

import copy
import os
from pathlib import Path
import shutil
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from positions import Index
from project import Snapshot
from session import Document, Server
from test_live import Client

A = "file:///p/a.spx"
B = "file:///p/b.spx"
ROOT = "id.root"


def fixture():
    s = object.__new__(Snapshot)
    s.status = "verified"
    s.base_revision = "base"
    s.revision = "candidate"
    s.graph_digest = "graph"
    s.contracts = None
    s._indexes = {}
    s.identities = []
    s.sites = []
    s.sources = {}
    s.declarations = {}
    buffers = {A: bytearray("// 🐝\n".encode()), B: bytearray("// 🐝\n".encode())}

    def declaration(uri, ident, name):
        buf = buffers[uri]
        start = len(buf)
        buf.extend(name.encode() + b"\n")
        site = dict(
            uri=uri,
            start=start,
            end=start + len(name),
            text=name,
            target=ident,
            kind="declaration",
            full_start=start,
            full_end=start + len(name),
        )
        s.sites.append(site)
        s.declarations[ident] = site

    def call(uri, caller, target):
        buf = buffers[uri]
        start = len(buf)
        buf.extend(b"call\n")
        s.sites.append(
            dict(
                uri=uri,
                start=start,
                end=start + 4,
                text="call",
                target=target,
                caller=caller,
                kind="call",
            )
        )

    declaration(A, ROOT, "root")
    for i in range(260):
        peer = f"id.peer{i:03d}"
        uri = A if i < 130 else B
        declaration(uri, peer, f"peer{i:03d}")
        call(uri, peer, ROOT)
        call(uri, peer, ROOT)
        call(A, ROOT, peer)
    s.sources = {key: bytes(value) for key, value in buffers.items()}
    s.sites.sort(key=lambda row: (row["uri"], row["start"]))
    return s


class HierarchyPartials(unittest.TestCase):
    def setUp(self):
        self.snapshot = fixture()
        self.server = Server(SimpleNamespace())
        self.server.phase = "ready"
        self.server.docs = {A: Document(self.snapshot.sources[A], 7, None, 2)}
        self.server.project = SimpleNamespace(read=lambda server: self.snapshot)

    def item(self, encoding):
        self.server.encoding = encoding
        position = Index(self.snapshot.sources[A], encoding).position(
            self.snapshot.declarations[ROOT]["start"]
        )
        return self.server.dispatch(
            dict(
                id=1,
                method="textDocument/prepareCallHierarchy",
                params=dict(textDocument=dict(uri=A), position=position),
            )
        )["result"][0]

    def request(self, item, method="callHierarchy/incomingCalls", token="part"):
        return self.server.dispatch(
            dict(id=2, method=method, params=dict(item=item, partialResultToken=token))
        )

    def test_incoming_outgoing_over_256_and_grouping(self):
        for encoding in ("utf-8", "utf-16"):
            item = self.item(encoding)
            for method, key, repeats in (
                ("callHierarchy/incomingCalls", "from", 2),
                ("callHierarchy/outgoingCalls", "to", 1),
            ):
                packets = self.request(item, method)
                self.assertEqual(packets[-1]["result"], [])
                rows = [r for p in packets[:-1] for r in p["params"]["value"]]
                self.assertEqual(len(rows), 260)
                self.assertEqual(
                    [r[key]["data"]["id"] for r in rows],
                    [f"id.peer{i:03d}" for i in range(260)],
                )
                self.assertTrue(all(len(r["fromRanges"]) == repeats for r in rows))
                self.assertTrue(
                    all(0 < len(p["params"]["value"]) <= 64 for p in packets[:-1])
                )
            with self.assertRaises(ValueError):
                self.server.dispatch(
                    dict(
                        id=2,
                        method="callHierarchy/incomingCalls",
                        params=dict(item=item),
                    )
                )

    def test_stale_forged_invalid_token_and_preflight(self):
        item = self.item("utf-16")
        for value in (True, None, [], 2**31, "x" * 257):
            with self.subTest(value=value), self.assertRaises(ValueError):
                self.request(item, token=value)
        forged = copy.deepcopy(item)
        forged["selectionRange"]["start"]["character"] += 1
        self.assertEqual(self.request(forged)["error"]["code"], -32801)
        self.server.docs[A].epoch += 1
        self.assertEqual(self.request(item)["error"]["code"], -32801)
        self.server.docs[A].epoch -= 1
        self.server.docs[A].source += b"changed"
        self.assertEqual(self.request(item)["error"]["code"], -32801)
        self.server.docs[A].source = self.snapshot.sources[A]
        self.server.project.read = lambda server: None
        self.assertEqual(self.request(item)["error"]["code"], -32801)
        self.server.project.read = lambda server: self.snapshot
        with patch("project_hierarchy_progress.MAX_GROUPS", 10):
            with self.assertRaises(ValueError):
                self.request(item)
        with patch("project_reference_progress.MAX_BODY", 200):
            with self.assertRaises(ValueError):
                self.request(item)
        with patch(
            "project_reference_progress.frame",
            side_effect=[b"ok", ValueError("bad frame")],
        ):
            with self.assertRaises(ValueError):
                self.request(item)


@unittest.skipUnless(os.environ.get("SPX"), "SPX required")
class LiveProjectHierarchy(unittest.TestCase):
    def test_more_than_256_callers_over_stdio(self):
        example = Path(__file__).resolve().parents[2] / "examples/calculator-project"
        with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR")) as dest:
            root = Path(dest)
            shutil.copytree(example / "src", root / "src")
            manifest = root / "semaprax.toml"
            shutil.copyfile(example / "semaprax.toml", manifest)
            scratch = root / "scratch"
            scratch.mkdir()
            app = root / "src/app.spx"
            tests = root / "src/tests.spx"
            core = root / "src/core.spx"

            def extra(prefix):
                return "".join(
                    f'\n@id("calculator.{prefix}.probe{i:03d}")\n'
                    f"fn probe_{prefix}_{i:03d}() -> i64\n{{\n    add(1, 2)\n}}\n"
                    for i in range(130)
                )

            overlay = app.read_text() + extra("app")
            tests.write_text(tests.read_text() + extra("tests"))
            client = Client(
                os.environ["SPX"],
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
                    dict(
                        textDocument=dict(
                            uri=app.as_uri(),
                            version=1,
                            text=overlay,
                            languageId="semaprax",
                        )
                    ),
                )
                self.assertEqual(client.receive()["params"]["diagnostics"], [])
                core_bytes = core.read_bytes()
                pos = Index(core_bytes).position(core_bytes.index(b"add("))
                client.send(
                    "textDocument/prepareCallHierarchy",
                    dict(textDocument=dict(uri=core.as_uri()), position=pos),
                    2,
                )
                (item,) = client.receive()["result"]
                client.send(
                    "callHierarchy/incomingCalls",
                    dict(item=item, partialResultToken="calls"),
                    3,
                )
                rows = []
                while True:
                    packet = client.receive()
                    if packet.get("id") == 3:
                        self.assertEqual(packet["result"], [])
                        break
                    self.assertEqual(packet["method"], "$/progress")
                    self.assertEqual(packet["params"]["token"], "calls")
                    rows.extend(packet["params"]["value"])
                ids = {row["from"]["data"]["id"] for row in rows}
                self.assertEqual(len(ids), 262)
                self.assertIn("calculator.app.main", ids)
                self.assertIn("calculator.tests.main", ids)
                self.assertEqual(sum(".probe" in ident for ident in ids), 260)
                self.assertEqual(app.read_text(), (example / "src/app.spx").read_text())
                self.assertEqual(len(rows), len(ids))
                # Change only a closed caller. The provider did not move, but
                # its old generation cannot authorize even the first frame.
                tests.write_text(tests.read_text().replace("add(1, 2)", "add(2, 1)", 1))
                client.send(
                    "callHierarchy/incomingCalls",
                    dict(item=item, partialResultToken="stale"),
                    4,
                )
                refused = client.receive()
                self.assertEqual(refused["id"], 4)
                self.assertEqual(refused["error"]["code"], -32801)
                client.send("shutdown", {}, 5)
                self.assertIsNone(client.receive()["result"])
                client.send("exit")
                self.assertEqual(client.proc.wait(timeout=10), 0)
            finally:
                client.close()
