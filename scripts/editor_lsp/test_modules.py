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


REVIEW_B = b"import alias;\nfn main() { let f = alias; f(); alias(); }\n"


def review_fixture():
    request, env = fixture()
    report = copy.deepcopy(env["projection"])
    report["functions"][1]["end"] = len(REVIEW_B) - 1
    start = REVIEW_B.index(b"alias", REVIEW_B.index(b"alias") + 1)
    indirect = REVIEW_B.index(b"f();")
    direct = REVIEW_B.rindex(b"alias")
    report["calls"] = [
        report["calls"][0],
        {
            "doc": 1,
            "caller": "b.main",
            "target": "a.score",
            "name": "alias",
            "start": direct,
            "end": direct + 5,
        },
    ]
    report["references"] = [
        {
            "doc": 1,
            "caller": "b.main",
            "target": "a.score",
            "name": "alias",
            "start": start,
            "end": start + 5,
        }
    ]
    report["indirect"] = [
        {
            "doc": 1,
            "caller": "b.main",
            "targets": ["a.score"],
            "resolution": "exact",
            "name": "f",
            "start": indirect,
            "end": indirect + 1,
        }
    ]
    request = compact({"moduleReview": [A.decode(), REVIEW_B.decode()]})
    env = {
        "schema": "semaprax.editor-module-review.v2",
        "request": digest(request),
        "projection": report,
        "diagnostics": [],
    }
    return request, env


class ReviewTests(unittest.TestCase):
    def setUp(self):
        self.request, self.env = review_fixture()
        self.proj, self.diags = modules.validate_review(
            [A, REVIEW_B], self.request, self.env
        )
        self.docs = {
            U0: SimpleNamespace(source=A, version=1, epoch=1),
            U1: SimpleNamespace(source=REVIEW_B, version=1, epoch=2),
        }

    def test_function_values_navigation(self):
        name = REVIEW_B.index(b"f();")
        params = at(REVIEW_B, U1, name)
        definition = modules.answer(
            self.docs, self.proj, "utf-16", U1, "textDocument/definition", params
        )
        self.assertEqual(definition["uri"], U0)
        params["context"] = {"includeDeclaration": False}
        self.assertEqual(
            len(
                modules.answer(
                    self.docs,
                    self.proj,
                    "utf-16",
                    U1,
                    "textDocument/references",
                    params,
                )
            ),
            4,
        )
        self.assertEqual(
            len(
                modules.answer(
                    self.docs,
                    self.proj,
                    "utf-16",
                    U1,
                    "textDocument/documentHighlight",
                    params,
                )
            ),
            4,
        )
        item = modules.answer(
            self.docs,
            self.proj,
            "utf-16",
            U1,
            "textDocument/prepareCallHierarchy",
            params,
        )[0]
        incoming = modules.answer(
            self.docs,
            self.proj,
            "utf-16",
            None,
            "callHierarchy/incomingCalls",
            {"item": item},
        )
        self.assertEqual(len(incoming[1]["fromRanges"]), 2)

    def test_dynamic_target_is_explicit(self):
        row = self.env["projection"]["indirect"][0]
        params = at(REVIEW_B, U1, REVIEW_B.index(b"f();"))
        for known in (["a.score"], []):
            row.update(targets=known, resolution="dynamic")
            proj, _ = modules.validate_review([A, REVIEW_B], self.request, self.env)

            def ask(method):
                return modules.answer(self.docs, proj, "utf-16", U1, method, params)

            with self.subTest(known=known):
                self.assertIsNone(ask("textDocument/definition"))
                hover = ask("textDocument/hover")["contents"]["value"]
                self.assertTrue(
                    hover.startswith(f"Dynamic target. Known: {len(known)}"), hover
                )
                self.assertEqual(
                    len(ask("textDocument/prepareCallHierarchy")), len(known)
                )

    def test_invalid_review_diagnostics_and_value_sites(self):
        mutations = [
            lambda e: e.__setitem__("request", "bad"),
            lambda e: e["projection"]["indirect"][0].__setitem__("caller", "a.score"),
            lambda e: e["projection"]["indirect"][0].__setitem__("start", True),
            lambda e: e["projection"]["indirect"][0].__setitem__("targets", []),
            lambda e: e["projection"]["indirect"][0].__setitem__("targets", "a.score"),
            lambda e: e["projection"]["indirect"][0].__setitem__(
                "targets", ["a.score", "a.score"]
            ),
            lambda e: e["projection"]["indirect"][0].__setitem__(
                "resolution", "possible"
            ),
            lambda e: e["projection"]["references"].clear(),
            lambda e: e["projection"]["references"][0].__setitem__("name", "wrong"),
            lambda e: e["diagnostics"].append(
                {
                    "doc": 0,
                    "code": "SPX-X001",
                    "message": "bad",
                    "start": None,
                    "end": None,
                }
            ),
        ]
        for number, mutate in enumerate(mutations):
            env = copy.deepcopy(self.env)
            mutate(env)
            with self.subTest(case=number), self.assertRaises(ValueError):
                modules.validate_review([A, REVIEW_B], self.request, env)
        env = copy.deepcopy(self.env)
        env["projection"] = None
        env["diagnostics"] = [
            {"doc": 1, "code": "SPX-X001", "message": "bad", "start": None, "end": None}
        ]
        self.assertEqual(
            modules.validate_review([A, REVIEW_B], self.request, env),
            (None, env["diagnostics"]),
        )
        env["diagnostics"][0]["start"] = 0
        with self.assertRaises(ValueError):
            modules.validate_review([A, REVIEW_B], self.request, env)


if __name__ == "__main__":
    unittest.main()
