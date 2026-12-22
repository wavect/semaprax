"""Client markup negotiation at every hover dispatch boundary."""

from unittest import TestCase
from unittest.mock import Mock

from session import Document, Server, format_hover
from wire import compact


URI = "file:///example.spx"
RANGE = {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}}
HOVER = {
    "contents": {"kind": "plaintext", "value": "*literal*\n```\nmore"},
    "range": RANGE,
}


class HoverFormats(TestCase):
    def server(self, formats=None, *, omitted=False):
        server = Server(Mock())
        hover = {} if omitted else {"contentFormat": formats}
        server.initialize({"capabilities": {"textDocument": {"hover": hover}}})
        server.phase = "ready"
        server.docs[URI] = Document(b"x", 1, None)
        return server

    def request(self, server):
        return server.dispatch(
            {
                "method": "textDocument/hover",
                "id": 1,
                "params": {
                    "textDocument": {"uri": URI},
                    "position": {"line": 0, "character": 0},
                },
            }
        )["result"]

    def test_negotiation_and_literal_rendering(self):
        for formats, expected in [
            (["markdown"], "markdown"),
            (["plaintext", "markdown"], "plaintext"),
            (["future", "markdown", "plaintext"], "markdown"),
            ([], None),
            (["future"], None),
        ]:
            with self.subTest(formats=formats):
                server = self.server(formats)
                self.assertEqual(server.hover_format, expected)
                value = format_hover(HOVER, expected)
                if expected is None:
                    self.assertIsNone(value)
                else:
                    self.assertEqual(value["range"], RANGE)
                    self.assertEqual(value["contents"]["kind"], expected)
                    if expected == "markdown":
                        self.assertEqual(
                            value["contents"]["value"], "~~~\n*literal*\n```\nmore\n~~~"
                        )
                    else:
                        self.assertEqual(value, HOVER)
        self.assertEqual(self.server(omitted=True).hover_format, "plaintext")
        self.assertIsNone(format_hover(None, "markdown"))

    def test_malformed_capabilities_are_rejected(self):
        for value in (None, "markdown", ["markdown", 1], {}):
            with self.subTest(value=value), self.assertRaises(ValueError):
                self.server(value)
        with self.assertRaises(ValueError):
            Server(Mock()).initialize({"capabilities": {"textDocument": {"hover": []}}})

    def test_all_dispatch_paths(self):
        for route in ("standalone", "group", "project"):
            for formats in (["markdown"], [], ["plaintext"]):
                with self.subTest(route=route, formats=formats):
                    server = self.server(formats)
                    if route == "standalone":
                        server.worker.outline.return_value = None
                        server.outline_answer = Mock(return_value=HOVER)
                    elif route == "group":
                        server.group = Mock(members={URI})
                        server.group.answer.return_value = HOVER
                    else:
                        snapshot = Mock(sources={URI: b"x"}, status="verified")
                        snapshot.agrees.return_value = True
                        snapshot.answer.return_value = HOVER
                        server.project = Mock()
                        server.project.read.return_value = snapshot
                    result = self.request(server)
                    if not formats:
                        self.assertIsNone(result)
                    else:
                        self.assertEqual(result["contents"]["kind"], formats[0])
                        self.assertEqual(result["range"], RANGE)

    def test_contract_limit_applies_after_rendering(self):
        from project_contracts import _LIMIT

        server = self.server(["markdown"])
        snapshot = Mock(sources={URI: b"x"}, status="verified", contracts={})
        snapshot.agrees.return_value = True
        server.project = Mock()
        server.project.read.return_value = snapshot
        base = {"contents": {"kind": "plaintext", "value": ""}, "range": RANGE}
        base["contents"]["value"] = "a" * (_LIMIT - len(compact(base)))
        snapshot.answer.return_value = base
        self.assertEqual(len(compact(base)), _LIMIT)
        self.assertIsNone(self.request(server))
        server.hover_format = "plaintext"
        self.assertEqual(self.request(server), base)
        server.hover_format = "markdown"
        base["contents"]["value"] = "ok"
        self.assertEqual(self.request(server)["contents"]["value"], "```\nok\n```")
