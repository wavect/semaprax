"""Source-bound opt-in diagnostic help through standard hover."""

import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock

from positions import Index
from projection import publish
from session import Document, Server
from test_live import Client

URI = "untitled:help.spx"
SOURCE = "// 🐝\n🐝 missing here".encode()
START = SOURCE.index(b"missing")


def diagnostic(start, end, help_text="use `right`"):
    return dict(
        severity="error",
        code="SPX-X",
        message="wrong name",
        location=dict(start=start, end=end),
        help=help_text,
    )


def request(server, position, version=1):
    return server.dispatch(
        dict(
            method="textDocument/hover",
            id=1,
            params=dict(textDocument=dict(uri=URI, version=version), position=position),
        )
    )["result"]


class DiagnosticHover(unittest.TestCase):
    def make(self, encoding="utf-16", enabled=True, fmt="plaintext"):
        worker = Mock()
        worker.outline.return_value = None
        server = Server(worker)
        server.initialize(
            dict(
                capabilities=dict(
                    general=dict(positionEncodings=[encoding]),
                    textDocument=dict(hover=dict(contentFormat=[fmt])),
                ),
                initializationOptions=dict(semapraxDiagnosticHelpHover=enabled),
            )
        )
        server.phase = "ready"
        rows = [
            diagnostic(START, START + 12),
            diagnostic(START, START + 7, "short"),
            diagnostic(START, START + 7, "later"),
        ]
        server.docs[URI] = Document(SOURCE, 1, publish(URI, 1, SOURCE, rows, encoding))
        return server

    def test_precedence_span_and_negotiation(self):
        for encoding in ("utf-8", "utf-16"):
            for fmt in ("plaintext", "markdown"):
                server = self.make(encoding, fmt=fmt)
                point = Index(SOURCE, encoding).position(START + 1)
                result = request(server, point)
                self.assertEqual(
                    result["range"], Index(SOURCE, encoding).range(START, START + 7)
                )
                self.assertIn("short", result["contents"]["value"])
                self.assertNotIn("later", result["contents"]["value"])
                self.assertEqual(result["contents"]["kind"], fmt)
                self.assertIsNone(
                    request(server, Index(SOURCE, encoding).position(START + 12))
                )
                self.assertIsNone(request(server, point, version=2))
                server.outline_answer = Mock(
                    return_value=dict(contents=dict(kind="plaintext", value="semantic"))
                )
                self.assertIn("semantic", request(server, point)["contents"]["value"])
        server = self.make(enabled=False)
        self.assertIsNone(request(server, Index(SOURCE).position(START)))

    def test_markdown_help_stays_inside_fence(self):
        server = self.make(fmt="markdown")
        message = "\n```\n[do not open](command:edit)\n~~~~~\n"
        server.docs[URI].publication = publish(
            URI, 1, SOURCE, [diagnostic(START, START + 7, message)], "utf-16"
        )
        text = request(server, Index(SOURCE).position(START))["contents"]["value"]
        self.assertIn(message, text)
        self.assertTrue(text.startswith("````\n") and text.endswith("\n````"))

    def test_forged_stale_and_missing_help_decline(self):
        for mutate in (
            lambda doc: setattr(doc, "version", 2),
            lambda doc: setattr(doc, "source", SOURCE + b" "),
            lambda doc: setattr(doc, "blocked", True),
            lambda doc: doc.publication["params"]["diagnostics"][0]["data"].update(
                source="wrong"
            ),
        ):
            server = self.make()
            mutate(server.docs[URI])
            self.assertIsNone(
                request(
                    server,
                    Index(SOURCE).position(START),
                    version=server.docs[URI].version,
                )
            )
        server = self.make()
        server.docs[URI].publication = publish(
            URI, 1, SOURCE, [diagnostic(START, START + 7, None)], "utf-16"
        )
        self.assertIsNone(request(server, Index(SOURCE).position(START)))
        with self.assertRaises(ValueError):
            self.make(enabled="yes")


@unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
class RealClient(unittest.TestCase):
    def test_help_in_real_diagnostic_and_edit_invalidation(self):
        source = '// 🐝\nmodule probe;\n@id("app.main") fn main() -> i64 { print(1) }\n'
        uri = "untitled:live-help.spx"
        with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR")) as root:
            for encoding in ("utf-8", "utf-16"):
                client = Client(os.environ["SPX"], Path(root))
                try:
                    client.send(
                        "initialize",
                        dict(
                            capabilities=dict(
                                general=dict(positionEncodings=[encoding])
                            ),
                            initializationOptions=dict(
                                semapraxDiagnosticHelpHover=True
                            ),
                        ),
                        1,
                    )
                    self.assertIn("result", client.receive())
                    client.send("initialized", {})
                    client.send(
                        "textDocument/didOpen",
                        dict(
                            textDocument=dict(
                                uri=uri, version=1, text=source, languageId="semaprax"
                            )
                        ),
                    )
                    publication = client.receive()["params"]
                    row = next(
                        r
                        for r in publication["diagnostics"]
                        if r["data"]["help"] and r["data"]["span"]
                    )
                    start = row["range"]["start"]
                    client.send(
                        "textDocument/hover",
                        dict(textDocument=dict(uri=uri, version=1), position=start),
                        2,
                    )
                    hover = client.receive()["result"]
                    self.assertIn(row["data"]["help"], hover["contents"]["value"])
                    client.send(
                        "textDocument/didChange",
                        dict(
                            textDocument=dict(uri=uri, version=2),
                            contentChanges=[dict(text=source.replace("print(1)", "1"))],
                        ),
                    )
                    client.receive()
                    client.send(
                        "textDocument/hover",
                        dict(textDocument=dict(uri=uri, version=1), position=start),
                        3,
                    )
                    self.assertIsNone(client.receive()["result"])
                    client.send(
                        "textDocument/didClose", dict(textDocument=dict(uri=uri))
                    )
                    self.assertEqual(client.receive()["params"]["diagnostics"], [])
                    # The same URI and version now denote different, valid text.
                    client.send(
                        "textDocument/didOpen",
                        dict(
                            textDocument=dict(
                                uri=uri,
                                version=1,
                                text=source.replace("print(1)", "1"),
                                languageId="semaprax",
                            )
                        ),
                    )
                    self.assertEqual(client.receive()["params"]["diagnostics"], [])
                    client.send(
                        "textDocument/hover",
                        dict(textDocument=dict(uri=uri, version=1), position=start),
                        4,
                    )
                    reopened = client.receive()["result"]
                    self.assertNotIn(row["data"]["help"], str(reopened))
                    client.send("shutdown", {}, 5)
                    client.receive()
                    client.send("exit")
                    self.assertEqual(client.proc.wait(timeout=10), 0)
                finally:
                    client.close()
