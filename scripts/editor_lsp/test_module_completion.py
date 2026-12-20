import copy
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import module_completion as completion
import module_rename
import modules
from positions import Index

URIS = ["file:///provider.spx", "file:///consumer.spx"]
SOURCES = [
    b"fn score(x: i64) -> i64 { x }\nfn other(x: i64) -> i64 { x }\n",
    b"import compute;\nimport alternate;\nfn local(y: i64) -> i64 { y }\nfn main() { compute(1); }\n",
]


def fixture():
    functions = []
    for doc, ident, name in [
        (0, "id.score", "score"),
        (0, "id.other", "other"),
        (1, "id.local", "local"),
        (1, "id.main", "main"),
    ]:
        source = SOURCES[doc]
        start = source.index(b"fn " + name.encode())
        ns = start + 3
        end = source.index(b"}", start) + 1
        functions.append(
            {
                "doc": doc,
                "id": ident,
                "name": name,
                "start": start,
                "end": end,
                "name_start": ns,
                "name_end": ns + len(name),
            }
        )
    imports = []
    for name, target in [("compute", "id.score"), ("alternate", "id.other")]:
        start = SOURCES[1].index(name.encode())
        imports.append(
            {
                "doc": 1,
                "target": target,
                "name": name,
                "start": start,
                "end": start + len(name),
            }
        )
    start = SOURCES[1].rindex(b"compute")
    call = {
        "doc": 1,
        "caller": "id.main",
        "target": "id.score",
        "name": "compute",
        "start": start,
        "end": start + 7,
    }
    report = modules.Projection(
        {
            "functions": functions,
            "imports": imports,
            "calls": [call],
            "references": [],
            "indirect": [],
        },
        SOURCES,
    )
    docs = {
        uri: SimpleNamespace(source=source, version=i + 1, epoch=i + 1, blocked=False)
        for i, (uri, source) in enumerate(zip(URIS, SOURCES))
    }
    return docs, report, call


class Worker:
    def __init__(self, report, call, corrupt=False, mutate=None):
        self.report, self.call, self.corrupt, self.mutate = (
            report,
            call,
            corrupt,
            mutate,
        )
        self.calls = 0

    def review(self, sources):
        self.calls += 1
        start = self.call["start"]
        candidate = sources[1][start:].split(b"(", 1)[0].decode()
        target = {"alternate": "id.other", "local": "id.local"}[candidate]
        expected_sources, expected = module_rename._candidate(
            SOURCES, self.report, [(1, start, self.call["end"], candidate)]
        )
        if sources != expected_sources:
            return None, []
        expected["calls"][0]["target"] = target
        if self.corrupt:
            expected["calls"][0]["target"] = "id.score"
        if self.mutate:
            self.mutate()
        return modules.Projection(copy.deepcopy(expected), sources), []


class CompletionTests(unittest.TestCase):
    def setUp(self):
        self.docs, self.report, self.call = fixture()
        self.worker = Worker(self.report, self.call)
        self.signatures = {
            "id.score": ([("x", "i64")], "i64"),
            "id.other": ([("arg", "i64")], "i64"),
            "id.local": ([("y", "i64")], "i64"),
            "id.main": ([], "unit"),
        }

    def answer(self, offset=None, encoding="utf-16"):
        offset = self.call["start"] if offset is None else offset
        params = {
            "textDocument": {"uri": URIS[1]},
            "position": Index(SOURCES[1], encoding).position(offset),
        }
        with patch.object(
            completion.module_signatures, "signatures", return_value=self.signatures
        ):
            return completion.answer(
                self.docs,
                self.report,
                encoding,
                URIS[1],
                "textDocument/completion",
                params,
                self.worker,
            )

    def test_exact_candidates_and_end_position(self):
        items = self.answer(self.call["end"])
        self.assertEqual([x["label"] for x in items], ["alternate", "local"])
        self.assertEqual([x["detail"] for x in items], ["id.other", "id.local"])
        self.assertTrue(
            all(
                x["kind"] == 3
                and x["textEdit"]["range"]
                == Index(SOURCES[1]).range(self.call["start"], self.call["end"])
                for x in items
            )
        )
        self.assertEqual(self.worker.calls, 2)
        self.assertEqual(self.answer(self.call["start"] - 1), [])

    def test_shape_filter_and_review_limit(self):
        self.signatures["id.local"] = ([("x", "u64")], "i64")
        self.assertEqual([x["label"] for x in self.answer()], ["alternate"])
        self.signatures["id.other"] = ([("x", "i64")], "bool")
        self.assertEqual(self.answer(), [])
        self.signatures["id.other"] = ([("x", "i64")], "i64")
        self.signatures["id.local"] = ([("x", "i64")], "i64")
        self.worker.calls = 0
        with patch.object(completion, "MAX_REVIEWS", 1):
            self.assertEqual(len(self.answer()), 1)
        self.assertEqual(self.worker.calls, 1)

    def test_refused_or_stale_reviews(self):
        self.worker.corrupt = True
        self.assertEqual(self.answer(), [])
        self.worker.corrupt = False
        self.worker.mutate = lambda: setattr(self.docs[URIS[0]], "epoch", 99)
        self.assertEqual(self.answer(), [])
        self.docs[URIS[0]].epoch = 1
        self.docs[URIS[0]].blocked = True
        self.assertEqual(self.answer(), [])
        self.docs[URIS[0]].blocked = False
        self.docs[URIS[1]].source += b" "
        self.assertEqual(self.answer(), [])


if __name__ == "__main__":
    unittest.main()
