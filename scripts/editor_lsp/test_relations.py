"""Synthetic tests for snapshot-bound in-memory relation projections."""

import copy
from types import SimpleNamespace
import unittest

from positions import Index
import relations

SOURCE = b"fn foo() { bar(); bar(); }\nfn bar() { foo(); }\n"
URI = "file:///probe.spx"


def node(ident, name, start, end, ns):
    return {
        "id": ident,
        "name": name,
        "kind": "function",
        "start": start,
        "end": end,
        "name_start": ns,
        "name_end": ns + len(name),
        "children": [],
    }


def snapshot():
    foo = node("id.foo", "foo", 0, SOURCE.index(b"\n"), 3)
    bar_start = SOURCE.index(b"fn bar")
    bar = node("id.bar", "bar", bar_start, len(SOURCE) - 1, bar_start + 3)
    calls = [
        {"caller": "id.foo", "target": "id.bar", "start": i, "end": i + 3}
        for i in (
            SOURCE.index(b"bar()"),
            SOURCE.index(b"bar()", SOURCE.index(b"bar()") + 1),
        )
    ]
    pos = SOURCE.rindex(b"foo()")
    calls.append({"caller": "id.bar", "target": "id.foo", "start": pos, "end": pos + 3})
    funcs = [
        {
            "id": n["id"],
            "name": n["name"],
            "start": n["name_start"],
            "end": n["name_end"],
        }
        for n in (foo, bar)
    ]
    return SimpleNamespace(
        source=SOURCE,
        version=7,
        epoch=9,
        outline=[foo, bar],
        sites={"functions": funcs, "calls": calls},
    )


def request(offset):
    return {"textDocument": {"uri": URI}, "position": Index(SOURCE).position(offset)}


class RelationsTests(unittest.TestCase):
    def setUp(self):
        self.doc = snapshot()

    def answer(self, method, params):
        return relations.answer(self.doc, URI, "utf-16", method, params)

    def test_highlights_and_grouped_calls(self):
        offset = SOURCE.index(b"bar()")
        highlights = self.answer("textDocument/documentHighlight", request(offset))
        self.assertEqual(len(highlights), 3)
        item = self.answer("textDocument/prepareCallHierarchy", request(offset))[0]
        incoming = self.answer("callHierarchy/incomingCalls", {"item": item})
        self.assertEqual(len(incoming), 1)
        self.assertEqual(incoming[0]["from"]["name"], "foo")
        self.assertEqual(len(incoming[0]["fromRanges"]), 2)
        outgoing = self.answer("callHierarchy/outgoingCalls", {"item": item})
        self.assertEqual(outgoing[0]["to"]["name"], "foo")
        self.assertEqual(len(outgoing[0]["fromRanges"]), 1)

    def test_stale_and_forged_items_fail_closed(self):
        item = self.answer("textDocument/prepareCallHierarchy", request(3))[0]
        for path, value in [
            (("data", "version"), True),
            (("data", "epoch"), 8),
            (("data", "source"), "wrong"),
            (("uri",), "file:///other"),
            (("selectionRange", "start", "line"), False),
        ]:
            modified = copy.deepcopy(item)
            target = modified
            for key in path[:-1]:
                target = target[key]
            target[path[-1]] = value
            self.assertEqual(
                self.answer("callHierarchy/incomingCalls", {"item": modified}), []
            )
        self.doc.epoch += 1
        self.assertEqual(self.answer("callHierarchy/incomingCalls", {"item": item}), [])
        self.doc.sites = None
        self.assertEqual(self.answer("textDocument/documentHighlight", request(3)), [])

    def test_workspace_search_bound_and_order(self):
        other = copy.deepcopy(self.doc)
        found = relations.search(
            {"file:///z": other, URI: self.doc}, "utf-16", {"query": "ID.FOO"}
        )
        self.assertEqual([x["location"]["uri"] for x in found], [URI, "file:///z"])
        self.assertEqual(found[0]["name"], "foo")
        self.doc.outline = None
        self.assertEqual(relations.search({URI: self.doc}, "utf-16", {"query": ""}), [])

    def test_corrupt_site_or_bool_offset_refuses(self):
        self.doc.sites["calls"][0]["start"] = True
        self.assertEqual(self.answer("textDocument/documentHighlight", request(3)), [])
        self.doc = snapshot()
        bad = request(3)
        bad["position"]["character"] = True
        self.assertEqual(self.answer("textDocument/prepareCallHierarchy", bad), [])


if __name__ == "__main__":
    unittest.main()
