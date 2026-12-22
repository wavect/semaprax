"""Partial references preserve complete authenticated project inventories."""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from positions import Index
from project import Snapshot
from session import Document, Server

TARGET = "calc.add"
PROVIDER = "file:///project/a.spx"
CONSUMER = "file:///project/b.spx"


def fixture():
    snapshot = object.__new__(Snapshot)
    snapshot.status = "verified"
    snapshot.contracts = None
    snapshot._indexes = {}
    snapshot.identities = []
    snapshot.sites = []
    snapshot.sources = {}
    for uri in (PROVIDER, CONSUMER):
        source = bytearray("// 🐝\n".encode())
        if uri == PROVIDER:
            source.extend(b"add\n")
            snapshot.sites.append(
                dict(
                    uri=uri,
                    start=len(source) - 4,
                    end=len(source) - 1,
                    target=TARGET,
                    kind="declaration",
                    text="add",
                )
            )
        else:
            source.extend(b"alias\n")
            snapshot.sites.append(
                dict(
                    uri=uri,
                    start=len(source) - 6,
                    end=len(source) - 1,
                    target=TARGET,
                    kind="alias",
                    text="alias",
                )
            )
        for _ in range(550):
            start = len(source)
            source.extend(b"add()\n")
            snapshot.sites.append(
                dict(
                    uri=uri,
                    start=start,
                    end=start + 3,
                    target=TARGET,
                    kind="call",
                    text="add",
                )
            )
        snapshot.sources[uri] = bytes(source)
    snapshot.sites.sort(key=lambda s: (s["uri"], s["start"]))
    return snapshot


class ProjectReferenceProgress(unittest.TestCase):
    def setUp(self):
        self.snapshot = fixture()
        self.server = Server(SimpleNamespace())
        self.server.phase = "ready"
        self.server.docs = {
            PROVIDER: Document(self.snapshot.sources[PROVIDER], 7, None)
        }
        self.server.project = SimpleNamespace(read=lambda server: self.snapshot)

    def request(self, encoding, include, token="token", uri=PROVIDER):
        self.server.encoding = encoding
        site = next(s for s in self.snapshot.sites if s["uri"] == uri)
        position = Index(self.snapshot.sources[uri], encoding).position(site["start"])
        return self.server.dispatch(
            dict(
                method="textDocument/references",
                id=1,
                params=dict(
                    textDocument=dict(uri=uri),
                    position=position,
                    context=dict(includeDeclaration=include),
                    partialResultToken=token,
                ),
            )
        )

    def test_many_open_and_closed_references_and_alias_selection(self):
        for encoding in ("utf-8", "utf-16"):
            for uri in (PROVIDER, CONSUMER):
                for include in (False, True):
                    packets = self.request(encoding, include, uri=uri)
                    self.assertEqual(packets[-1]["result"], [])
                    values = [
                        loc
                        for packet in packets[:-1]
                        for loc in packet["params"]["value"]
                    ]
                    self.assertEqual(len(values), 1102 if include else 1100)
                    self.assertEqual(
                        len({(v["uri"], v["range"]["start"]["line"]) for v in values}),
                        len(values),
                    )
                    self.assertEqual(
                        [x["uri"] for x in values], sorted(x["uri"] for x in values)
                    )
                    self.assertTrue(
                        all(0 < len(p["params"]["value"]) <= 64 for p in packets[:-1])
                    )
        site = self.snapshot.sites[0]
        old = self.server.dispatch(
            dict(
                method="textDocument/references",
                id=2,
                params=dict(
                    textDocument=dict(uri=PROVIDER),
                    position=Index(self.snapshot.sources[PROVIDER]).position(
                        site["start"]
                    ),
                    context=dict(includeDeclaration=True),
                ),
            )
        )
        self.assertEqual(old["result"], [])

    def test_invalid_token_stale_and_preflight_refusals(self):
        for value in (True, None, [], 2**31, "x" * 257):
            with self.subTest(value=value), self.assertRaises(ValueError):
                self.request("utf-16", False, token=value)
        self.server.docs[PROVIDER].source += b"changed"
        self.assertEqual(self.request("utf-16", True)["error"]["code"], -32801)
        self.server.docs[PROVIDER].source = self.snapshot.sources[PROVIDER]
        self.server.project.read = lambda server: None
        self.assertEqual(self.request("utf-16", True)["error"]["code"], -32801)
        self.server.project.read = lambda server: self.snapshot
        with patch("project_reference_progress.MAX_REFERENCES", 10):
            with self.assertRaises(ValueError):
                self.request("utf-16", False)
        with patch("project_reference_progress.MAX_BODY", 200):
            with self.assertRaises(ValueError):
                self.request("utf-16", False)


@unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
class LiveReferences(unittest.TestCase):
    def test_closed_file_fanout_over_stdio(self):
        from test_live import Client

        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            sample = Path(__file__).resolve().parents[2] / "examples/calculator-project"
            shutil.copytree(sample / "src", root / "src")
            manifest = root / "semaprax.toml"
            shutil.copyfile(sample / "semaprax.toml", manifest)
            scratch = root / "scratch"
            scratch.mkdir()
            core = root / "src/core.spx"
            source = (
                core.read_text() + '\n@id("calculator.fan")\nfn fan() -> i64 { 1 }\n'
            )
            for i in range(110):
                source += (
                    f'\n@id("calculator.batch_{i}")\nfn batch_{i}() -> i64 {{ '
                    + " + ".join(["fan()"] * 10)
                    + " }\n"
                )
            core.write_text(source)
            subprocess.run(
                [os.environ["SPX"], "fmt", str(manifest)],
                capture_output=True,
                check=True,
                timeout=30,
            )
            source = core.read_text()
            index = Index(source.encode())
            expected = []
            offset = source.index("fn fan(") + 3
            while offset != -1:
                pos = len(source[:offset].encode())
                expected.append(
                    dict(uri=core.as_uri(), range=index.range(pos, pos + 3))
                )
                offset = source.find("fan(", offset + 3)
            self.assertEqual(len(expected), 1101)
            client = Client(
                Path(os.environ["SPX"]).resolve(),
                scratch,
                project=manifest,
                project_flags=("--project-session",),
            )
            try:
                client.send("initialize", {"capabilities": {}}, 1)
                self.assertIn("result", client.receive())
                client.send("initialized", {})
                params = dict(
                    textDocument=dict(uri=core.as_uri()),
                    position=expected[0]["range"]["start"],
                    context=dict(includeDeclaration=True),
                )
                client.send("textDocument/references", params, 2)
                self.assertEqual(client.receive()["result"], [])
                client.send(
                    "textDocument/references",
                    dict(params, partialResultToken="refs"),
                    3,
                )
                for start in range(0, len(expected), 64):
                    packet = client.receive()
                    self.assertEqual(
                        packet.get("method"), "$/progress", str(packet)[:150]
                    )
                    self.assertEqual(
                        packet["params"],
                        dict(token="refs", value=expected[start : start + 64]),
                    )
                self.assertEqual(client.receive(), dict(jsonrpc="2.0", id=3, result=[]))
            finally:
                client.close()


class WireProtocol(unittest.TestCase):
    def test_packets_are_standard_progress_and_preflighted(self):
        import project_reference_progress as progress

        snapshot = fixture()
        params = dict(
            position=Index(snapshot.sources[PROVIDER]).position(
                snapshot.sites[0]["start"]
            ),
            context=dict(includeDeclaration=False),
            partialResultToken=7,
        )
        packets = progress.packets(snapshot, {}, "utf-16", PROVIDER, params, 3)
        self.assertEqual(packets[-1], dict(jsonrpc="2.0", id=3, result=[]))
        self.assertTrue(
            all(
                p["method"] == "$/progress" and p["params"]["token"] == 7
                for p in packets[:-1]
            )
        )
        with patch(
            "project_reference_progress.frame",
            side_effect=[b"ok", ValueError("bad frame")],
        ):
            with self.assertRaises(ValueError):
                progress.packets(snapshot, {}, "utf-16", PROVIDER, params, 3)
