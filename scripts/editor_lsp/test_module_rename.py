"""Synthetic controls for group rename planning and candidate replay."""

import copy
import json
from types import SimpleNamespace
import unittest

import module_rename as rename
import modules
from positions import Index

SOURCES = [
    b"fn score() { score(); }\n",
    b"import score;\nfn main() { score(); }\n",
    b"import compute;\nfn main() { let f = compute; f(); compute(); }\n",
]
URIS = ["file:///a", "file:///b", "file:///c"]


def fixture():
    functions, imports, calls = [], [], []
    for i, source in enumerate(SOURCES):
        name = b"score" if i == 0 else b"main"
        start = source.index(b"fn " + name)
        ns = start + 3
        ident = "core.score" if i == 0 else f"app{i}.main"
        functions.append(
            {
                "doc": i,
                "id": ident,
                "name": name.decode(),
                "start": start,
                "end": len(source) - 1,
                "name_start": ns,
                "name_end": ns + len(name),
            }
        )
        if i:
            alias = b"score" if i == 1 else b"compute"
            pos = source.index(alias)
            imports.append(
                {
                    "doc": i,
                    "target": "core.score",
                    "name": alias.decode(),
                    "start": pos,
                    "end": pos + len(alias),
                }
            )
        else:
            alias = b"score"
        pos = source.rindex(alias)
        calls.append(
            {
                "doc": i,
                "caller": ident,
                "target": "core.score",
                "name": alias.decode(),
                "start": pos,
                "end": pos + len(alias),
            }
        )
    ref = SOURCES[2].index(b"compute", SOURCES[2].index(b"let f"))
    ind = SOURCES[2].index(b"f()")
    refs = [
        {
            "doc": 2,
            "caller": "app2.main",
            "target": "core.score",
            "name": "compute",
            "start": ref,
            "end": ref + 7,
        }
    ]
    indirect = [
        {
            "doc": 2,
            "caller": "app2.main",
            "targets": ["core.score"],
            "resolution": "exact",
            "name": "f",
            "start": ind,
            "end": ind + 1,
        }
    ]
    return modules.Projection(
        {
            "functions": functions,
            "imports": imports,
            "calls": calls,
            "references": refs,
            "indirect": indirect,
        },
        SOURCES,
    )


class Worker:
    def __init__(self, report, edits, corrupt=False):
        self.sources, self.expected = rename._candidate(SOURCES, report, edits)
        self.corrupt = corrupt

    def review(self, sources):
        if sources != self.sources:
            return None, ["bad source"]
        value = copy.deepcopy(self.expected)
        if self.corrupt:
            value["calls"].pop()
        return modules.Projection(value, sources), []


class RenameTests(unittest.TestCase):
    def setUp(self):
        self.report = fixture()
        self.docs = {
            uri: SimpleNamespace(source=s, version=i + 1, epoch=i + 10)
            for i, (uri, s) in enumerate(zip(URIS, SOURCES))
        }

    def params(self, doc, token, new="estimate"):
        return {
            "textDocument": {"uri": URIS[doc]},
            "position": Index(SOURCES[doc]).position(SOURCES[doc].index(token)),
            "newName": new,
        }

    def test_provider_and_custom_alias_are_distinct(self):
        edits = rename._plan(self.report, "core.score", None, None, "estimate")
        self.assertEqual([e[0] for e in edits], [0, 0, 1, 1])
        out = rename.answer(
            self.docs,
            self.report,
            "utf-16",
            URIS[0],
            "textDocument/rename",
            self.params(0, b"score"),
            Worker(self.report, edits),
        )
        self.assertEqual(
            [c["textDocument"] for c in out["documentChanges"]],
            [{"uri": URIS[0], "version": 1}, {"uri": URIS[1], "version": 2}],
        )
        alias_edits = rename._plan(self.report, "core.score", 2, "compute", "estimate")
        self.assertEqual([e[0] for e in alias_edits], [2, 2, 2])
        self.assertNotIn(SOURCES[2].index(b"f()"), [e[1] for e in alias_edits])
        out = rename.answer(
            self.docs,
            self.report,
            "utf-16",
            URIS[2],
            "textDocument/rename",
            self.params(2, b"compute"),
            Worker(self.report, alias_edits),
        )
        self.assertEqual(
            [c["textDocument"]["uri"] for c in out["documentChanges"]], [URIS[2]]
        )

    def test_refusals_replay_and_snapshot(self):
        edits = rename._plan(self.report, "core.score", None, None, "estimate")
        args = (self.docs, self.report, "utf-16", URIS[0], "textDocument/rename")
        self.assertIsNone(
            rename.answer(
                *args,
                self.params(0, b"score"),
                Worker(self.report, edits, corrupt=True),
            )
        )
        for name in ("main", "score", "if", "UPPER", "bad-name"):
            self.assertIsNone(
                rename.answer(
                    *args, self.params(0, b"score", name), Worker(self.report, edits)
                )
            )
        self.docs[URIS[0]].source += b" "
        self.assertIsNone(
            rename.answer(*args, self.params(0, b"score"), Worker(self.report, edits))
        )

    def test_cli_wire_and_byte_limit(self):
        edits = rename._plan(self.report, "core.score", None, None, "estimate")
        raw = rename.encode(
            SOURCES,
            self.report,
            "core.score",
            "estimate",
            65536,
            Worker(self.report, edits),
        )

        def packed(limit):
            return rename.encode(
                SOURCES,
                self.report,
                "core.score",
                "estimate",
                limit,
                Worker(self.report, edits),
                packed=True,
            )

        short = packed(4096)
        self.assertEqual(short, packed(len(short)))
        self.assertLess(len(short), len(raw))
        with self.assertRaises(ValueError):
            packed(len(short) - 1)
        self.assertEqual(json.loads(short)[5], 5)
        value = json.loads(raw)
        self.assertEqual(value[0], "semaprax.module-rename.v1")
        self.assertEqual(value[3:5], ["core.score", "estimate"])
        self.assertEqual(value[5], [list(e) for e in edits])
        with self.assertRaises(ValueError):
            rename.encode(
                SOURCES,
                self.report,
                "core.score",
                "estimate",
                len(raw) - 1,
                Worker(self.report, edits),
            )


if __name__ == "__main__":
    unittest.main()
