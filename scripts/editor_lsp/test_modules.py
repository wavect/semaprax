"""Synthetic explicit module-group projection and drift controls."""

import copy
from types import SimpleNamespace
import unittest

import modules
from positions import Index
from projection import digest
from wire import compact

A = b"fn score() { score(); }\n"
B = b"import alias;\nfn main() { alias(); alias(); }\n"
U0, U1 = "file:///a.spx", "file:///b.spx"


def fixture():
    score = A.index(b"score")
    local = A.rindex(b"score")
    imp = B.index(b"alias")
    main = B.index(b"main")
    first = B.index(b"alias", imp + 1)
    second = B.index(b"alias", first + 1)
    report = {
        "functions": [
            {
                "doc": 0,
                "id": "a.score",
                "name": "score",
                "start": 0,
                "end": len(A) - 1,
                "name_start": score,
                "name_end": score + 5,
            },
            {
                "doc": 1,
                "id": "b.main",
                "name": "main",
                "start": B.index(b"fn main"),
                "end": len(B) - 1,
                "name_start": main,
                "name_end": main + 4,
            },
        ],
        "imports": [
            {
                "doc": 1,
                "target": "a.score",
                "name": "alias",
                "start": imp,
                "end": imp + 5,
            }
        ],
        "calls": [
            {
                "doc": 0,
                "caller": "a.score",
                "target": "a.score",
                "name": "score",
                "start": local,
                "end": local + 5,
            },
            {
                "doc": 1,
                "caller": "b.main",
                "target": "a.score",
                "name": "alias",
                "start": first,
                "end": first + 5,
            },
            {
                "doc": 1,
                "caller": "b.main",
                "target": "a.score",
                "name": "alias",
                "start": second,
                "end": second + 5,
            },
        ],
    }
    request = compact({"modules": [A.decode(), B.decode()]})
    env = {
        "schema": "semaprax.editor-modules.v1",
        "request": digest(request),
        "projection": report,
    }
    return request, env


def docs():
    return {
        U0: SimpleNamespace(source=A, version=1, epoch=1),
        U1: SimpleNamespace(source=B, version=2, epoch=2),
    }


def at(source, uri, offset):
    return {"textDocument": {"uri": uri}, "position": Index(source).position(offset)}


class ModuleTests(unittest.TestCase):
    def setUp(self):
        self.request, self.env = fixture()
        self.proj = modules.validate([A, B], self.request, self.env)
        self.docs = docs()

    def answer(self, method, uri, params, **kwargs):
        return modules.answer(
            self.docs, self.proj, "utf-16", uri, method, params, **kwargs
        )

    def test_cross_document_navigation_and_hierarchy(self):
        position = at(B, U1, B.index(b"alias"))
        definition = self.answer("textDocument/definition", U1, position)
        self.assertEqual(definition["uri"], U0)
        position["context"] = {"includeDeclaration": True}
        self.assertEqual(len(self.answer("textDocument/references", U1, position)), 5)
        position["context"] = {"includeDeclaration": False}
        self.assertEqual(len(self.answer("textDocument/references", U1, position)), 3)
        self.assertEqual(
            len(self.answer("textDocument/documentHighlight", U1, position)), 3
        )
        item = self.answer("textDocument/prepareCallHierarchy", U1, position)[0]
        incoming = self.answer("callHierarchy/incomingCalls", None, {"item": item})
        self.assertEqual([x["from"]["name"] for x in incoming], ["score", "main"])
        self.assertEqual(len(incoming[1]["fromRanges"]), 2)
        self.docs[U1].version += 1
        self.assertEqual(
            self.answer("callHierarchy/incomingCalls", None, {"item": item}), []
        )

    def test_refusal_and_bad_reports(self):
        env = copy.deepcopy(self.env)
        env["projection"] = None
        self.assertIsNone(modules.validate([A, B], self.request, env))
        for problem in ("digest", "alias", "bool", "owner", "order"):
            env = copy.deepcopy(self.env)
            if problem == "digest":
                env["request"] = "bad"
            if problem == "alias":
                env["projection"]["calls"][1]["name"] = "score"
            if problem == "bool":
                env["projection"]["functions"][0]["doc"] = False
            if problem == "owner":
                env["projection"]["calls"][1]["caller"] = "a.score"
            if problem == "order":
                env["projection"]["calls"].reverse()
            with self.assertRaises(ValueError):
                modules.validate([A, B], self.request, env)
        with self.assertRaises(ValueError):
            modules.validate([A, B], b"{}", self.env)

    def test_current_source_and_item_type_binding(self):
        item = self.answer(
            "textDocument/prepareCallHierarchy", U0, at(A, U0, A.index(b"score"))
        )[0]
        item["selectionRange"]["start"]["line"] = False
        self.assertEqual(
            self.answer("callHierarchy/incomingCalls", None, {"item": item}), []
        )
        self.docs[U0].source += b" "
        self.assertEqual(self.answer("workspace/symbol", None, {"query": ""}), [])

    def test_document_and_workspace_symbols(self):
        result = self.answer(
            "textDocument/documentSymbol",
            U1,
            {"textDocument": {"uri": U1}},
            hierarchical=True,
        )
        self.assertEqual(result[0]["name"], "main")
        symbols = self.answer("workspace/symbol", None, {"query": "A.SCORE"})
        self.assertEqual([s["location"]["uri"] for s in symbols], [U0])


if __name__ == "__main__":
    unittest.main()
