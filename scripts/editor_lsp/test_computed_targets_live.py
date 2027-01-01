"""Opt-in real-compiler navigation and rename over computed callback targets."""

import os
from pathlib import Path
import tempfile
import unittest

import modules
from positions import Index, changes
from test_live import Client
from worker import Worker

PROVIDER = """module core;
@id("core.score") fn score(x: i64) -> i64 { x }
@id("core.rate") fn rate(x: i64) -> i64 { x + 1 }
""".encode()
# The scalar before the calls has different UTF-8 and UTF-16 widths.
CONSUMER = """module app;
use function @id("core.score") from core as score;
use function @id("core.rate") from core as rate;
@id("app.relay") fn relay(callback: fn(i64) -> i64, v: i64) -> i64 { callback(v) }
@id("app.pick") fn pick(flag: bool) -> i64 {
    let first = score;
    let second = rate;
    let same = if flag { first } else { let again = first; again };
    let mixed = if flag { same } else { second };
    let rate = same;
    let leaf = '🌿'; same(1) + mixed(2) + rate(3)
}
""".encode()
URIS = ["mem:core", "mem:app"]


@unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
class ComputedTargetsLive(unittest.TestCase):
    def setUp(self):
        self.compiler = Path(os.environ["SPX"]).resolve()
        root = tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR"))
        self.addCleanup(root.cleanup)
        self.scratch = Path(root.name)

    def test_navigation_and_rename(self):
        for encoding in ("utf-16", "utf-8"):
            with self.subTest(encoding=encoding):
                client = Client(self.compiler, self.scratch)
                try:
                    self.exercise(client, encoding)
                finally:
                    client.close()

    def graph(self, sources):
        """Checked identities without offsets or renamed spellings."""
        worker = Worker(self.compiler, self.scratch)
        try:
            report, diagnostics = worker.review(sources)
        finally:
            worker.close()
        self.assertEqual(diagnostics, [])
        self.assertIsNotNone(report)
        rows = {"functions": [f["id"] for f in report["functions"]]}
        for key in ("imports", "calls", "references", "indirect"):
            rows[key] = [
                (
                    r["doc"],
                    r.get("caller"),
                    modules.targets_of(r),
                    r.get("resolution"),
                )
                for r in report[key]
            ]
        return rows

    def exercise(self, client, encoding):
        serial = 0

        def request(method, params):
            nonlocal serial
            serial += 1
            client.send(method, params, serial)
            while True:
                reply = client.receive()
                if "id" in reply:
                    break
                self.assertEqual(reply["method"], "textDocument/publishDiagnostics")
            self.assertEqual(reply["id"], serial, reply)
            self.assertNotIn("error", reply)
            return reply["result"]

        def point(source, needle):
            return {
                "textDocument": {"uri": URIS[1]},
                "position": Index(source, encoding).position(source.index(needle)),
            }

        def declaration(name):
            start = PROVIDER.index(b"fn " + name) + 3
            return {
                "uri": URIS[0],
                "range": Index(PROVIDER, encoding).range(start, start + len(name)),
            }

        request(
            "initialize",
            {
                "capabilities": {
                    "general": {"positionEncodings": [encoding]},
                    "workspace": {"workspaceEdit": {"documentChanges": True}},
                },
                "initializationOptions": {
                    "semapraxModules": URIS,
                    "semapraxModuleProfile": "review",
                },
            },
        )
        client.send("initialized", {})
        for uri, source in zip(URIS, (PROVIDER, CONSUMER)):
            client.send(
                "textDocument/didOpen",
                {
                    "textDocument": {
                        "uri": uri,
                        "languageId": "semaprax",
                        "version": 1,
                        "text": source.decode(),
                    }
                },
            )

        def define(needle):
            return request("textDocument/definition", point(CONSUMER, needle))

        score, rate = declaration(b"score"), declaration(b"rate")
        self.assertEqual(define(b"same(1)"), score)
        self.assertEqual(define(b"rate(3)"), score)
        self.assertEqual(define(b"mixed(2)"), [rate, score])
        self.assertIsNone(define(b"callback(v)"))
        for needle, text in (
            (b"mixed(2)", "Possible targets: 2"),
            (b"callback(v)", "Dynamic target. Known: 0"),
        ):
            hover = request("textDocument/hover", point(CONSUMER, needle))
            self.assertTrue(hover["contents"]["value"].startswith(text), hover)
        # A local is not a spelling of its target.
        for needle in (b"same(1)", b"mixed(2)", b"rate(3)", b"callback(v)"):
            at = point(CONSUMER, needle)
            self.assertIsNone(request("textDocument/prepareRename", at))
            self.assertIsNone(
                request("textDocument/rename", {**at, "newName": "estimate"})
            )
        # `let second = first` still checks, but the earlier local captures it.
        captured = point(CONSUMER, b"rate;\n    let same")
        self.assertIsNone(
            request("textDocument/rename", {**captured, "newName": "first"})
        )

        at = point(CONSUMER, b"score;\n    let second")
        edit = request("textDocument/rename", {**at, "newName": "estimate"})
        sources = [PROVIDER, CONSUMER]
        self.assertEqual(
            [c["textDocument"] for c in edit["documentChanges"]],
            [{"uri": uri, "version": 1} for uri in URIS],
        )
        for i, change in enumerate(edit["documentChanges"]):
            edits = [
                {"range": e["range"], "text": e["newText"]}
                for e in reversed(change["edits"])
            ]
            sources[i] = changes(sources[i], edits, encoding)
        self.assertIn(b"let first = estimate;", sources[1])
        self.assertIn("'🌿'; same(1) + mixed(2) + rate(3)".encode(), sources[1])
        self.assertEqual(self.graph([PROVIDER, CONSUMER]), self.graph(sources))

        # The peer no longer checks, so the group offers no target or edit.
        broken = PROVIDER.replace(b"{ x }", b"{ missing }")
        for version, text, usable in ((2, broken, False), (3, PROVIDER, True)):
            client.send(
                "textDocument/didChange",
                {
                    "textDocument": {"uri": URIS[0], "version": version},
                    "contentChanges": [{"text": text.decode()}],
                },
            )
            renamed = request("textDocument/rename", {**at, "newName": "estimate"})
            if usable:
                self.assertEqual(define(b"mixed(2)"), [rate, score])
                # A repaired peer has a new version. The first edit is stale.
                self.assertEqual(
                    [c["textDocument"] for c in renamed["documentChanges"]],
                    [
                        {"uri": URIS[0], "version": version},
                        {"uri": URIS[1], "version": 1},
                    ],
                )
            else:
                self.assertIsNone(renamed)
                self.assertIsNone(define(b"mixed(2)"))
        self.assertIsNone(request("shutdown", {}))
        client.send("exit")
        self.assertEqual(client.proc.wait(timeout=30), 0)


if __name__ == "__main__":
    unittest.main()
