"""Navigate closed files and unsaved aliases through real stdio and compiler checks."""

import os
from pathlib import Path
import tempfile
import unittest

from positions import Index
from test_live import Client


@unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
class ProjectLive(unittest.TestCase):
    def test_project_locations_open_overlay_discard_and_disk_reauthentication(self):
        compiler = Path(os.environ["SPX"]).resolve()
        sample = Path(__file__).resolve().parents[2] / "examples/calculator-project"
        with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR")) as temp:
            root = Path(temp) / "host #1"
            (root / "src").mkdir(parents=True)
            scratch = Path(temp) / "scratch"
            scratch.mkdir()
            for filename in [
                "semaprax.toml",
                "src/app.spx",
                "src/core.spx",
                "src/tests.spx",
            ]:
                (root / filename).write_bytes((sample / filename).read_bytes())
            (root / "src/unlisted.spx").write_text(
                'module extra;\n@id("hidden") fn hidden() -> i64 { 0 }\n'
            )
            for flags in (
                (),
                ("--project-session",),
                ("--project-wide",),
                ("--project-session", "--project-wide"),
            ):
                if "--project-wide" in flags:
                    for member in ("tests", "core"):
                        path = root / "src" / (member + ".spx")
                        path.write_bytes(
                            (sample / "src" / path.name).read_bytes()
                            + b"//"
                            + b"x" * (136 << 10)
                            + b"\n"
                        )
                for encoding in ("utf-16", "utf-8"):
                    with self.subTest(encoding=encoding, flags=flags):
                        client = Client(
                            compiler,
                            scratch,
                            project=root / "semaprax.toml",
                            project_flags=flags,
                        )
                        try:
                            self.exercise(client, root, encoding)
                        finally:
                            client.close()

    def exercise(self, client, root, encoding):
        serial = 0

        def ask(method, **params):
            nonlocal serial
            serial += 1
            client.send(method, params, serial)
            response = client.receive()
            self.assertEqual(response.get("id"), serial, response)
            self.assertNotIn("error", response)
            return response["result"]

        def at(path, source, needle):
            return {
                "textDocument": {"uri": path.as_uri()},
                "position": Index(source, encoding).position(source.index(needle)),
            }

        app, core, tests = [
            root / f"src/{name}.spx" for name in ("app", "core", "tests")
        ]
        text, provider = app.read_bytes(), core.read_bytes()
        uri = app.as_uri()
        definition = "textDocument/definition"
        refs = "textDocument/references"
        symbols = "workspace/symbol"
        client_folder = (root / "src").as_uri()
        ask(
            "initialize",
            capabilities={"general": {"positionEncodings": [encoding]}},
            rootUri=client_folder,
            workspaceFolders=[{"name": "untrusted", "uri": client_folder}],
        )
        client.send("initialized", {})
        self.assertEqual(ask(symbols, query="hidden"), [])
        self.assertIn("%231", uri)
        start = provider.index(b"add(")
        target = {
            "uri": core.as_uri(),
            "range": Index(provider, encoding).range(start, start + 3),
        }
        expected = [
            {
                "name": "add",
                "kind": 12,
                "containerName": "calculator.add",
                "location": target,
            }
        ]
        self.assertEqual(ask(symbols, query="CALCULATOR.ADD"), expected)
        for token in [b"calculator.add", b"add;", b"add(multiply"]:
            self.assertEqual(ask(definition, **at(app, text, token)), target)
        self.assertEqual(
            ask(definition, **at(core, provider, b"calculator.add")), target
        )
        closed = at(core, provider, b"add(")
        calls = ask(refs, **closed, context={"includeDeclaration": False})
        self.assertEqual([x["uri"] for x in calls], [uri, tests.as_uri()])
        rows = ask(refs, **closed, context={"includeDeclaration": True})
        self.assertEqual(
            [x["uri"] for x in rows],
            [uri, uri, core.as_uri(), tests.as_uri(), tests.as_uri()],
        )
        self.assertEqual(rows[2], target)
        self.assertIsNone(
            ask(
                definition,
                **dict(closed, textDocument={"uri": core.as_uri(), "version": 3}),
            )
        )
        self.assertIsNone(
            ask(definition, **at(root / "src/unlisted.spx", text, b"add;"))
        )

        # A second spelling of the provider must not leave the disk version
        # available for cross-file requests. Closing it restores the project.
        alternate = core.as_uri().replace("file:///", "file://localhost/", 1)
        client.send(
            "textDocument/didOpen",
            {"textDocument": {"uri": alternate, "version": 1, "text": "invalid"}},
        )
        packet = client.receive()["params"]
        self.assertEqual(packet["uri"], alternate)
        self.assertEqual(packet["diagnostics"][0]["code"], "project-unavailable")
        self.assertEqual(ask(symbols, query="calculator.add"), [])
        self.assertIsNone(ask(definition, **at(app, text, b"add;")))
        client.send("textDocument/didClose", {"textDocument": {"uri": alternate}})
        self.assertEqual(client.receive()["params"]["diagnostics"], [])
        self.assertEqual(ask(definition, **at(app, text, b"add;")), target)

        # A local alias changes width while the provider remains closed.
        edited = text.replace(b"as add;", b"as plus;").replace(
            b"add(multiply", b"plus(multiply"
        )
        client.send(
            "textDocument/didOpen",
            {"textDocument": {"uri": uri, "version": 1, "text": edited.decode()}},
        )
        packet = client.receive()
        self.assertEqual(packet["method"], "textDocument/publishDiagnostics")
        self.assertEqual(packet["params"]["diagnostics"], [])
        self.assertEqual(ask(symbols, query="calculator.add"), expected)
        self.assertEqual(len(ask(symbols, query="calculator.app.main")), 1)
        self.assertEqual(ask(definition, **at(app, edited, b"plus;")), target)
        self.assertEqual(ask(definition, **at(app, edited, b"plus(")), target)
        updated = ask(refs, **closed, context={"includeDeclaration": False})
        a = edited.index(b"plus(")
        self.assertEqual(
            updated[0], {"uri": uri, "range": Index(edited, encoding).range(a, a + 4)}
        )
        self.assertNotEqual(updated[0], calls[0])
        self.assertEqual(app.read_bytes(), text)
        bad = {"line": 1000, "character": 0}
        client.send(
            "textDocument/didChange",
            dict(
                textDocument={"uri": uri, "version": 2},
                contentChanges=[{"range": {"start": bad, "end": bad}, "text": ""}],
            ),
        )
        self.assertEqual(client.receive()["method"], "window/logMessage")
        self.assertEqual(
            client.receive()["params"]["diagnostics"][0]["code"], "project-unavailable"
        )
        self.assertEqual(ask(symbols, query="calculator.add"), [])
        self.assertIsNone(ask(definition, **closed))
        client.send("textDocument/didClose", {"textDocument": {"uri": uri}})
        self.assertEqual(client.receive()["params"]["diagnostics"], [])
        self.assertEqual(
            ask(refs, **closed, context={"includeDeclaration": False}), calls
        )

        # The host compiler must notice a closed provider change without any
        # path from a client and must not serve stale hits after a refusal.
        try:
            core.write_bytes(provider.replace(b"fn add(", b"fn increase("))
            names = ask(symbols, query="calculator.add")
            self.assertEqual([x["name"] for x in names], ["increase"])
            self.assertEqual(
                ask(definition, **at(app, text, b"add;")), names[0]["location"]
            )
            core.write_bytes(b"invalid")
            self.assertEqual(ask(symbols, query="calculator.add"), [])
            self.assertIsNone(ask(definition, **at(app, text, b"add;")))
        finally:
            core.write_bytes(provider)
        client.send(
            "workspace/didChangeWatchedFiles",
            {"changes": [{"uri": "file:///ignored.spx", "type": 3}]},
        )
        self.assertEqual(ask(symbols, query="calculator.add"), expected)
        ask("shutdown")
        client.send("exit")
        self.assertEqual(client.proc.wait(timeout=10), 0)
