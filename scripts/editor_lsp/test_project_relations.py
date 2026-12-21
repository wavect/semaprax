"""Live closed project hierarchy, diagnostics and independent disk rechecks."""

import copy
import os
from pathlib import Path
import tempfile
import unittest

from positions import Index
from test_live import Client
from wire import frame


EXTRA = b"""module calculator.extra;

@id("extra.add")
fn add(left: i64, right: i64) -> i64
{
    left + right
}

@id("extra.double")
fn double(value: i64) -> i64
    requires add(value, 0) >= 0
    ensures result == add(value, value)
{
    add(value, value)
}
"""


@unittest.skipUnless(os.environ.get("SPX"), "SPX required")
class ProjectRelations(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"])
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name) / "project with space"
        (self.root / "src").mkdir(parents=True)
        self.manifest = self.root / "semaprax.toml"
        example = Path(__file__).resolve().parents[2] / "examples/calculator-project"
        self.manifest.write_bytes(
            (example / "semaprax.toml")
            .read_bytes()
            .replace(b'"src/tests.spx"]', b'"src/extra.spx", "src/tests.spx"]')
        )
        for name in ("app", "core", "tests"):
            path = f"src/{name}.spx"
            (self.root / path).write_bytes((example / path).read_bytes())
        self.path("extra").write_bytes(EXTRA)
        self.seq = 0

    def path(self, name):
        return self.root / f"src/{name}.spx"

    def uri(self, name):
        return self.path(name).as_uri()

    def begin(self, encoding="utf-16", refresh=False, compact=False, pull=True):
        self.encoding = encoding
        self.client = Client(os.environ["SPX"], self.root.parent, project=self.manifest)
        self.addCleanup(self.client.close)
        caps = dict(
            general=dict(positionEncodings=[encoding]),
            workspace=dict(diagnostics=dict(refreshSupport=refresh)),
        )
        if pull:
            caps["textDocument"] = dict(diagnostic={})
        options = dict(semapraxDiagnosticProfile="compact") if compact else {}
        result = self.ask(
            "initialize", capabilities=caps, initializationOptions=options
        )
        if pull:
            self.assertTrue(
                result["capabilities"]["diagnosticProvider"]["interFileDependencies"]
            )
        self.client.send("initialized", {})

    def end(self):
        self.assertIsNone(self.ask("shutdown"))
        self.client.send("exit")
        self.assertEqual(self.client.proc.wait(timeout=10), 0)
        self.client.close()

    def ask(self, method, **params):
        self.seq += 1
        self.client.send(method, params, self.seq)
        reply = self.client.receive()
        self.assertEqual(reply.get("id"), self.seq, reply)
        self.assertIn("result", reply)
        return reply["result"]

    def at(self, method, name, needle):
        data = self.path(name).read_bytes()
        return self.ask(
            "textDocument/" + method,
            textDocument=dict(uri=self.uri(name)),
            position=Index(data, self.encoding).position(data.index(needle)),
        )

    def open(self, name, data):
        self.client.send(
            "textDocument/didOpen",
            dict(textDocument=dict(uri=self.uri(name), version=1, text=data.decode())),
        )

    def change(self, name, data):
        self.client.send(
            "textDocument/didChange",
            dict(
                textDocument=dict(uri=self.uri(name), version=2),
                contentChanges=[dict(text=data.decode())],
            ),
        )

    def test_incoming_outgoing_and_stale(self):
        for encoding in ("utf-8", "utf-16", "utf-32"):
            self.begin(encoding)
            (item,) = self.at("prepareCallHierarchy", "app", b"add(multiply")
            self.assertEqual(item["uri"], self.uri("core"))
            self.assertEqual(
                [item], self.at("prepareCallHierarchy", "app", b"calculator.add")
            )
            self.assertEqual(
                [item], self.at("prepareCallHierarchy", "core", b"calculator.add")
            )
            self.assertEqual(item["data"]["id"], "calculator.add")
            incoming = self.ask("callHierarchy/incomingCalls", item=item)
            self.assertEqual(
                [x["from"]["uri"] for x in incoming],
                [self.uri("app"), self.uri("tests")],
            )
            outgoing = self.ask("callHierarchy/outgoingCalls", item=incoming[0]["from"])
            self.assertEqual(
                {x["to"]["name"] for x in outgoing},
                {"add", "subtract", "divide", "multiply"},
            )
            self.assertEqual(
                next(x for x in outgoing if x["to"]["name"] == "add")["fromRanges"],
                incoming[0]["fromRanges"],
            )
            forged = copy.deepcopy(item)
            forged["selectionRange"]["start"]["character"] = True
            self.assertEqual(self.ask("callHierarchy/incomingCalls", item=forged), [])
            self.assertIn(
                "calculator.add",
                self.at("hover", "app", b"add(multiply")["contents"]["value"],
            )
            highlights = self.at("documentHighlight", "app", b"add(multiply")
            self.assertGreaterEqual(len(highlights), 2)
            (contract,) = self.at("prepareCallHierarchy", "extra", b"add(value, 0)")
            (edge,) = self.ask("callHierarchy/incomingCalls", item=contract)
            self.assertEqual(edge["from"]["data"]["id"], "extra.double")
            self.assertEqual(
                edge["fromRanges"],
                [
                    Index(EXTRA, encoding).range(start, start + 3)
                    for start in range(len(EXTRA))
                    if EXTRA.startswith(b"add(value,", start)
                ],
            )
            self.open("tests", self.path("tests").read_bytes())
            self.assertEqual(self.ask("callHierarchy/incomingCalls", item=item), [])
            (fresh,) = self.at("prepareCallHierarchy", "core", b"add(left")
            self.assertEqual(
                len(self.ask("callHierarchy/incomingCalls", item=fresh)), 2
            )
            self.path("extra").write_bytes(
                EXTRA.replace(b"left + right", b"left - right")
            )
            self.assertEqual(self.ask("callHierarchy/incomingCalls", item=fresh), [])
            self.path("extra").write_bytes(EXTRA)
            self.end()

    def workspace(self, rows=()):
        previous = [
            dict(uri=r["uri"], value=r["resultId"]) for r in rows if "resultId" in r
        ]
        return self.ask("workspace/diagnostic", previousResultIds=previous)["items"]

    def test_pull_rechecks_without_watcher_and_retracts(self):
        self.begin(compact=True)
        base = self.workspace()
        self.assertEqual(
            [r["uri"] for r in base],
            sorted(self.uri(n) for n in ("app", "core", "tests", "extra")),
        )
        self.assertTrue(all(r["version"] is None and r["items"] == [] for r in base))
        self.assertTrue(all(r["kind"] == "unchanged" for r in self.workspace(base)))
        self.client.send(
            "workspace/diagnostic",
            dict(previousResultIds=[], partialResultToken="closed"),
            900,
        )
        for expected in base:
            self.assertEqual(
                self.client.receive(),
                dict(
                    jsonrpc="2.0",
                    method="$/progress",
                    params=dict(token="closed", value=dict(items=[expected])),
                ),
            )
        self.assertEqual(
            self.client.receive(), dict(jsonrpc="2.0", id=900, result=dict(items=[]))
        )
        self.assertEqual(
            self.ask(
                "textDocument/diagnostic",
                textDocument=dict(uri="file:///not-an-authorized-project.spx"),
            ),
            dict(kind="full", items=[]),
        )
        self.path("extra").write_bytes(EXTRA.replace(b"left + right", b"left - right"))
        changed = self.workspace(base)
        self.assertTrue(all(r["kind"] == "full" for r in changed))
        self.path("extra").unlink()
        cleared = self.workspace(changed)
        self.assertEqual(len(cleared), 4)
        self.assertTrue(all("resultId" not in r and r["items"] == [] for r in cleared))
        self.path("extra").write_bytes(EXTRA)
        self.assertEqual(len(self.workspace()), 4)
        self.end()

    def test_broken_provider_refresh_and_recovery(self):
        self.begin(refresh=True, compact=True)
        source = self.path("core").read_bytes()
        self.open("core", source.replace(b"calculator.add", b"calculator.sum"))
        signal = self.client.receive()
        self.assertEqual(signal["method"], "workspace/diagnostic/refresh")
        broken = self.workspace()
        self.assertEqual(len(broken), 4)
        self.assertTrue(all(r["items"] for r in broken))
        consumer = next(r for r in broken if r["uri"] == self.uri("app"))
        self.assertIn("identity", consumer["items"][0]["message"])
        self.assertEqual(set(consumer["items"][0]), {"message", "severity", "range"})
        self.assertEqual(self.at("prepareCallHierarchy", "app", b"add(multiply"), [])
        self.change("core", source)
        self.client.proc.stdin.write(
            frame(dict(jsonrpc="2.0", id=signal["id"], result=None))
        )
        self.assertEqual(self.client.receive()["method"], signal["method"])
        self.assertTrue(all(r["items"] == [] for r in self.workspace(broken)))
        self.assertEqual(self.path("core").read_bytes(), source)
        self.end()

    def test_push_project_rejection_preserves_local_span(self):
        self.begin(pull=False)
        app = self.path("app").read_bytes()
        self.open("app", app.replace(b"multiply(6", b"multiply(missing"))
        packet = self.client.receive()
        self.assertEqual(packet["method"], "textDocument/publishDiagnostics")
        diagnostic = packet["params"]["diagnostics"][0]
        self.assertTrue(diagnostic["code"].startswith("SPX-"), diagnostic)
        self.assertEqual(diagnostic["range"]["start"]["line"], 9)
        self.change("app", app)
        self.assertEqual(self.client.receive()["params"]["diagnostics"], [])
        self.end()
