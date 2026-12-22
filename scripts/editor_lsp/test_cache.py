"""Check compiler invocation counts across the editor document lifecycle."""

from unittest.mock import Mock, patch
import unittest

from test_outline import SOURCE, URI, envelope
from session import Server
import outline


class Cache(unittest.TestCase):
    def setUp(self):
        self.server = Server(Mock(check=Mock(return_value=[])))
        self.server.initialize({})
        self.server.phase = "ready"
        self.open(URI)

    def open(self, uri):
        self.server.sync(
            "textDocument/didOpen",
            {"textDocument": {"uri": uri, "version": 1, "text": SOURCE.decode()}},
        )

    def request(self, method="documentSymbol", uri=URI, **params):
        return self.server.dispatch(
            {
                "method": "textDocument/" + method,
                "id": 1,
                "params": {"textDocument": {"uri": uri}, **params},
            }
        )["result"]

    def change(self, version, changes):
        self.server.sync(
            "textDocument/didChange",
            {
                "textDocument": {"uri": URI, "version": version},
                "contentChanges": changes,
            },
        )

    def test_snapshot_isolation_and_invalidation(self):
        rows = outline.validate(SOURCE, envelope())
        with patch.object(self.server.worker, "outline", return_value=rows) as load:
            self.assertTrue(self.request())
            self.assertTrue(self.request("foldingRange"))
            point = {"line": 1, "character": 2}
            for method in ("hover", "definition"):
                self.assertTrue(self.request(method, position=point))
            self.assertTrue(self.request("selectionRange", positions=[point]))
            self.change(1, [])
            self.assertTrue(self.request())
            self.assertEqual(load.call_count, 1)
            other = URI + "2"
            self.open(other)
            self.assertTrue(self.request(uri=other))
            self.change(2, [{"text": SOURCE.decode()}])
            self.assertTrue(self.request())
            self.assertEqual(load.call_count, 3)
            with self.assertRaises(ValueError):
                self.change(3, [])
            self.assertIsNone(self.server.docs[URI].outline)
            self.assertEqual(self.request(), [])
            self.assertTrue(self.request(uri=other))
            self.assertEqual(load.call_count, 3)
            self.change(4, [{"text": SOURCE.decode()}])
            self.assertTrue(self.request())
            self.server.sync(
                "textDocument/didSave",
                {"textDocument": {"uri": URI}, "text": "different"},
            )
            self.assertIsNone(self.server.docs[URI].outline)
            self.assertEqual(self.request(), [])
            self.server.sync("textDocument/didClose", {"textDocument": {"uri": URI}})
            self.open(URI)
            self.assertTrue(self.request())
            self.assertEqual(load.call_count, 5)

    def test_first_mixed_hover_does_not_start_a_call_site_process(self):
        rows = outline.validate(SOURCE, envelope())
        self.server.worker.outline.return_value = rows
        with patch("navigation.answer") as calls:
            self.assertTrue(self.request("hover", position={"line": 1, "character": 2}))
            self.assertTrue(
                self.request("definition", position={"line": 1, "character": 2})
            )
            self.assertTrue(self.request())
            calls.assert_not_called()
        self.server.worker.outline.assert_called_once_with(SOURCE)
        self.server.worker.symbols.assert_not_called()

    def test_field_answer_survives_warming_the_call_index(self):
        self.server.worker.outline.return_value = outline.validate(SOURCE, envelope())
        self.server.worker.symbols.return_value = {"functions": [], "calls": []}
        point = {"line": 1, "character": 3}
        for encoding in ("utf-16", "utf-8"):
            for kind in ("plaintext", "markdown"):
                with self.subTest(encoding=encoding, kind=kind):
                    self.server.encoding = encoding
                    self.server.hover_format = kind
                    doc = self.server.docs[URI]
                    doc.sites = None
                    before = self.request("hover", position=point)
                    location = self.request("definition", position=point)
                    self.assertEqual(before["contents"]["kind"], kind)
                    self.assertIn("field.id", before["contents"]["value"])
                    self.assertEqual(before["range"], location["range"])
                    self.server.worker.symbols.assert_not_called()
                    doc.sites = self.server.worker.symbols.return_value
                    self.assertEqual(self.request("hover", position=point), before)
                    self.assertEqual(
                        self.request("definition", position=point), location
                    )
                    self.server.worker.symbols.assert_not_called()

    def test_refusal_never_cached(self):
        with patch.object(
            self.server.worker,
            "outline",
            side_effect=[None, outline.validate(SOURCE, envelope())],
        ) as load:
            self.assertEqual(self.request(), [])
            self.assertTrue(self.request())
            self.assertEqual(load.call_count, 2)
