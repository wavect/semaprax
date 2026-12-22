import copy
from types import SimpleNamespace
import unittest

import module_tokens
import modules
from positions import Index
from projection import digest
from test_modules import A, REVIEW_B, U0, U1, review_fixture
from wire import compact


def setup():
    request, env = review_fixture()
    projection, _ = modules.validate_review([A, REVIEW_B], request, env)
    docs = {
        U0: SimpleNamespace(
            source=A,
            version=1,
            epoch=1,
            tokens=None,
            previous_tokens=None,
            blocked=False,
        ),
        U1: SimpleNamespace(
            source=REVIEW_B,
            version=1,
            epoch=2,
            tokens=None,
            previous_tokens=None,
            blocked=False,
        ),
    }
    return docs, projection, env


def answer(docs, projection, method, params=None, encoding="utf-16", *, sparse=False):
    return module_tokens.answer(
        docs,
        projection,
        encoding,
        U1,
        "textDocument/" + method,
        {"textDocument": {"uri": U1}, **(params or {})},
        8,
        sparse=sparse,
    )


def rebind(docs, env):
    sources = [d.source for d in docs.values()]
    request = compact({"moduleReview": [s.decode() for s in sources]})
    env = copy.deepcopy(env)
    env["request"] = digest(request)
    return modules.validate_review(sources, request, env)[0]


def replay(before, edits):
    result = list(before)
    for edit in reversed(edits):
        result[edit["start"] : edit["start"] + edit["deleteCount"]] = edit.get(
            "data", []
        )
    return result


class ModuleTokenTests(unittest.TestCase):
    def test_tokens_range_selection_and_folding(self):
        docs, projection, _ = setup()
        full = answer(docs, projection, "semanticTokens/full")
        self.assertEqual(len(full["data"]), 25)
        idx = Index(REVIEW_B)
        alias = REVIEW_B.index(b"alias")
        limited = answer(
            docs,
            projection,
            "semanticTokens/range",
            {"range": idx.range(alias, alias + 5)},
        )
        self.assertEqual(len(limited["data"]), 5)
        name = REVIEW_B.index(b"main")
        selection = answer(
            docs,
            projection,
            "selectionRange",
            {"positions": [idx.position(name), idx.position(len(REVIEW_B))]},
        )
        self.assertEqual(selection[0]["range"], idx.range(name, name + 4))
        self.assertIn("parent", selection[0])
        self.assertEqual(selection[1]["range"]["start"], selection[1]["range"]["end"])
        self.assertEqual(answer(docs, projection, "foldingRange"), [])

    def test_utf32_group_tokens_and_delta(self):
        docs, projection, env = setup()
        first = answer(docs, projection, "semanticTokens/full", encoding="utf-32")
        docs[U1].previous_tokens = docs[U1].tokens
        docs[U1].tokens = None
        docs[U1].source += "// 🐝\n".encode()
        docs[U1].epoch = 3
        docs[U1].version = 2
        updated = rebind(docs, env)
        delta = answer(
            docs,
            updated,
            "semanticTokens/full/delta",
            {"previousResultId": first["resultId"]},
            "utf-32",
        )
        full = answer(docs, updated, "semanticTokens/full", encoding="utf-32")
        self.assertEqual(replay(first["data"], delta["edits"]), full["data"])
        self.assertNotEqual(first["resultId"], full["resultId"])

    def test_delta_binding_and_peer_invalidation(self):
        docs, projection, env = setup()
        first = answer(docs, projection, "semanticTokens/full")
        same = answer(
            docs,
            projection,
            "semanticTokens/full/delta",
            {"previousResultId": first["resultId"]},
        )
        self.assertEqual(same["edits"], [])
        docs[U1].previous_tokens = docs[U1].tokens
        docs[U1].tokens = None
        docs[U1].source += b"// edited\n"
        docs[U1].epoch = 3
        docs[U1].version = 2
        updated = rebind(docs, env)
        delta = answer(
            docs,
            updated,
            "semanticTokens/full/delta",
            {"previousResultId": first["resultId"]},
        )
        full = answer(docs, updated, "semanticTokens/full")
        self.assertEqual(replay(first["data"], delta["edits"]), full["data"])
        sparse = answer(
            docs,
            updated,
            "semanticTokens/full/delta",
            {"previousResultId": first["resultId"]},
            sparse=True,
        )
        self.assertEqual(replay(first["data"], sparse["edits"]), full["data"])
        self.assertEqual(sparse["resultId"], full["resultId"])
        docs[U0].source += b"// peer\n"
        docs[U0].epoch = 4
        docs[U0].version = 2
        changed_peer = rebind(docs, env)
        fallback = answer(
            docs,
            changed_peer,
            "semanticTokens/full/delta",
            {"previousResultId": full["resultId"]},
        )
        self.assertIn("data", fallback)
        self.assertEqual(
            answer(
                docs,
                changed_peer,
                "semanticTokens/full/delta",
                {"previousResultId": full["resultId"]},
                sparse=True,
            ),
            fallback,
        )
        self.assertNotEqual(fallback["resultId"], full["resultId"])
        docs[U0].blocked = True
        with self.assertRaises(ValueError):
            answer(docs, changed_peer, "semanticTokens/full")

    def test_stale_projection_invalid_range_and_unknown_baseline(self):
        docs, projection, _ = setup()
        unknown = answer(
            docs,
            projection,
            "semanticTokens/full/delta",
            {"previousResultId": "unknown"},
        )
        self.assertIn("data", unknown)
        with self.assertRaises(ValueError):
            answer(
                docs,
                projection,
                "semanticTokens/range",
                {
                    "range": {
                        "start": {"line": 1, "character": 9},
                        "end": {"line": 1, "character": 0},
                    }
                },
            )
        projection["calls"].clear()
        with self.assertRaises(ValueError):
            answer(docs, projection, "semanticTokens/full")


if __name__ == "__main__":
    unittest.main()
