"""Pure paging tests over retained, validated lint reviews."""

from types import SimpleNamespace
from unittest import TestCase

from lint_support import lint_pages
from projection import digest
from session import Document
from wire import compact

URI = "untitled:🦆"
TARGET = dict(uri=URI, version=4)
RULE = "SPX-LINT009"


def document(epoch=1, version=4):
    source = "🦆 true true\r\ntrue x".encode()
    doc = Document(source, version, None, epoch)
    doc.review = dict(
        source=digest(source),
        complete=False,
        compiler_warnings=1,
        functions=[
            dict(id="app.a", persistent=True, skipped=None),
            dict(id="app.b", persistent=True, skipped=None),
            dict(id="implicit", persistent=False, skipped="unsupported_body"),
        ],
        total=4,
        findings=[
            dict(function="app.a", code=RULE, subject="ensures", start=5, end=9),
            dict(function="app.a", code=RULE, subject="ensures", start=10, end=14),
            dict(function="app.b", code=RULE, subject="requires", start=16, end=20),
            dict(function="app.b", code="SPX-LINT004", subject="x", start=21, end=22),
        ],
    )
    return doc


class Pages(TestCase):
    def setUp(self):
        self.server = SimpleNamespace(
            lint_nonce="a" * 32, encoding="utf-16", docs={URI: document()}
        )

    def request(self, **params):
        params.setdefault("textDocument", TARGET)
        return lint_pages.answer(self.server, 1, params)

    def result(self, **params):
        return self.request(**params)["result"]

    def error(self, expected, **params):
        response = self.request(**params)
        self.assertNotIn("result", response)
        self.assertEqual(response["error"]["code"], expected, response)

    def test_exact_filters_duplicates_and_coverage(self):
        first = self.result(code=RULE, function="app.a", limit=1)
        self.assertEqual(first["version"], 4)
        self.assertEqual(first["source"], digest(self.server.docs[URI].source))
        self.assertEqual(first["total"], 4)
        self.assertEqual(first["matched"], 2)
        self.assertEqual(first["counts"], {RULE: 2})
        self.assertEqual(first["compilerWarnings"], 1)
        second = self.result(code=RULE, function="app.a", cursor=first["nextCursor"])
        self.assertIsNone(second["nextCursor"])
        items = first["items"] + second["items"]
        self.assertEqual(items, self.result(function="app.a")["items"])
        self.assertEqual([x["range"]["start"]["character"] for x in items], [3, 8])
        self.assertEqual(self.result(code=RULE)["matched"], 3)
        empty = self.result(code="SPX-LINT004", function="app.a")
        self.assertEqual(empty["items"], [])
        self.assertIsNone(empty["nextCursor"])
        self.assertFalse(empty["complete"])
        self.assertEqual(empty["incomplete"], 1)
        self.assertEqual(empty["counts"], {})
        self.assertEqual(
            empty,
            self.result(
                code="SPX-LINT004", function="app.a", maxBytes=len(compact(empty))
            ),
        )
        self.error(
            -32803,
            code="SPX-LINT004",
            function="app.a",
            maxBytes=len(compact(empty)) - 1,
        )

    def test_cursor_tracks_only_its_document_and_view(self):
        first = self.result(limit=1)
        cursor = first["nextCursor"]
        self.server.docs["untitled:other"] = document()
        self.assertEqual(first, self.result(limit=1))
        self.assertEqual(
            self.result(cursor=cursor)["items"], self.result()["items"][1:]
        )
        self.error(
            -32801, cursor=cursor, textDocument=dict(uri="untitled:other", version=4)
        )
        self.error(-32801, cursor=cursor, code=RULE)
        self.error(-32801, cursor=cursor, function="app.a")
        self.error(-32801, cursor="2" + cursor[1:])
        self.server.encoding = "utf-8"
        self.error(-32801, cursor=cursor)
        items = self.result()["items"]
        self.assertEqual(items[0]["range"]["start"], {"line": 0, "character": 5})
        self.assertEqual(items[2]["range"]["start"], {"line": 1, "character": 0})
        self.server.encoding = "utf-16"
        self.server.lint_nonce = "b" * 32
        self.error(-32801, cursor=cursor)
        self.server.lint_nonce = "a" * 32
        self.server.docs[URI] = document(epoch=2)
        self.error(-32801, cursor=cursor)

    def test_missing_stale_blocked_and_unavailable(self):
        self.error(-32801, textDocument=dict(uri=URI, version=3))
        self.error(-32801, textDocument=dict(uri="untitled:missing", version=4))
        doc = self.server.docs[URI]
        doc.review = None
        self.error(-32803)
        doc.block()
        self.error(-32801)

    def test_bytes_charge_escaped_unicode_and_continuation(self):
        self.server.docs[URI].review["findings"][0]["subject"] = 'café 🦆 "\\' * 8
        first = self.result(limit=1)
        self.assertIsNotNone(first["nextCursor"])
        cost = len(compact(first))
        self.assertEqual(first, self.result(maxBytes=cost))
        self.error(-32803, maxBytes=cost - 1)
        all_items = self.result()
        total = len(compact(all_items))
        self.assertEqual(all_items, self.result(maxBytes=total))
        short = self.result(maxBytes=total - 1)
        self.assertEqual(short["items"], all_items["items"][:-1])
        self.assertLessEqual(len(compact(short)), total - 1)
        final = self.result(cursor=short["nextCursor"])
        self.assertIsNone(final["nextCursor"])
        self.assertEqual(final["items"], all_items["items"][-1:])
        self.error(-32803, cursor=short["nextCursor"], maxBytes=len(compact(final)) - 1)

    def test_invalid_shapes_and_unknown_selectors(self):
        for key, bad in (
            (
                "textDocument",
                [
                    None,
                    {"uri": URI},
                    dict(TARGET, version=True),
                    dict(TARGET, path="x"),
                ],
            ),
            ("limit", [None, True, 0, 65, 1.0]),
            ("maxBytes", [False, -1, 0, 1.5, 1048577]),
            ("function", [False, "", "app", "implicit", None, []]),
            ("code", [None, [], "SPX-LINT000", "SPX-LINT014", 42]),
            ("cursor", [None, False, "", "0." + "0" * 64, "9" * 100]),
            ("unknown", [True]),
        ):
            for value in bad:
                with self.subTest(key=key, value=value):
                    self.error(-32602, **{key: value})
