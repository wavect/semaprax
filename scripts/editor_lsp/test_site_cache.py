"""Synthetic coverage of snapshot-bound compiler call-site caching."""

import copy
import re
import unittest
from unittest.mock import Mock, patch

import navigation
import outline
from positions import Index
from projection import digest
from session import Server

URI = "file:///cache.spx"
SOURCE = b"fn foo() { bar(); bar(); }\nfn bar() { foo(); }\n"


def inventory(source):
    matches = list(re.finditer(rb"fn ([a-z_]+)\(\) \{([^}]*)\}", source))
    if len(matches) != 2:
        raise ValueError("bad fixture")
    ids = ["id.foo", "id.bar"]
    nodes = []
    for match, ident in zip(matches, ids):
        name = match.group(1).decode()
        nodes.append(
            {
                "id": ident,
                "name": name,
                "kind": "function",
                "start": match.start(),
                "end": match.end(),
                "name_start": match.start(1),
                "name_end": match.end(1),
                "children": [],
            }
        )
    names = {node["name"]: node["id"] for node in nodes}
    calls = []
    for match, owner in zip(matches, ids):
        for call in re.finditer(rb"([a-z_]+)\(\)", match.group(2)):
            name = call.group(1).decode()
            start = match.start(2) + call.start(1)
            calls.append(
                {
                    "caller": owner,
                    "target": names[name],
                    "start": start,
                    "end": start + len(name),
                }
            )
    report = {
        "functions": [
            {
                "id": node["id"],
                "name": node["name"],
                "start": node["name_start"],
                "end": node["name_end"],
            }
            for node in nodes
        ],
        "calls": calls,
    }
    receipt = {
        "schema": "semaprax.editor-buffer.v1",
        "operation": "symbols",
        "source_sha256": digest(source),
        "projection": report,
    }
    envelope = {
        "schema": "semaprax.editor-buffer.v1",
        "operation": "outline",
        "source_sha256": digest(source),
        "projection": {"schema": "semaprax.outline.v1", "declarations": nodes},
    }
    verified = outline.validate(source, envelope)
    return verified, receipt


class SiteCacheTests(unittest.TestCase):
    def setUp(self):
        worker = Mock()
        worker.check.return_value = []
        worker.outline.side_effect = lambda source: inventory(source)[0]
        worker.symbols.side_effect = lambda source, rows: navigation.validate_symbols(
            source, rows, inventory(source)[1]
        )
        self.worker = worker
        self.server = Server(worker)
        self.server.initialize(
            {
                "capabilities": {
                    "workspace": {"workspaceEdit": {"documentChanges": True}},
                    "textDocument": {"rename": {"prepareSupport": True}},
                }
            }
        )
        self.server.phase = "ready"
        self.open(SOURCE)

    def open(self, source):
        self.server.sync(
            "textDocument/didOpen",
            {"textDocument": {"uri": URI, "version": 1, "text": source.decode()}},
        )

    def change(self, version, changes):
        self.server.sync(
            "textDocument/didChange",
            {
                "textDocument": {"uri": URI, "version": version},
                "contentChanges": changes,
            },
        )

    def request(self, method, **extra):
        return self.server.dispatch(
            {
                "method": "textDocument/" + method,
                "id": 1,
                "params": {"textDocument": {"uri": URI}, **extra},
            }
        )["result"]

    def references(self, source, name):
        offset = source.index(name.encode() + b"()")
        return self.request(
            "references",
            position=Index(source).position(offset),
            context={"includeDeclaration": True},
        )

    def test_hits_invalidate_by_snapshot_and_block_reopen(self):
        current = SOURCE
        self.assertEqual(len(self.references(current, "bar")), 3)
        self.assertEqual(len(self.references(current, "bar")), 3)
        self.assertEqual(self.worker.symbols.call_count, 1)
        self.change(1, [{"text": "stale"}])
        self.assertEqual(len(self.references(current, "bar")), 3)
        self.assertEqual(self.worker.symbols.call_count, 1)
        for version, replacement in (
            (2, current.replace(b"bar", b"baz")),
            (3, current.replace(b"bar", b"long_name")),
            (4, current.replace(b"bar(); bar();", b"  bar();   bar();")),
        ):
            current = replacement
            self.change(version, [{"text": current.decode()}])
            name = "baz" if version == 2 else "long_name" if version == 3 else "bar"
            refs = self.references(current, name)
            offsets = [
                current.index(name.encode() + b"()"),
                current.index(
                    name.encode() + b"()", current.index(name.encode() + b"()") + 1
                ),
                current.index(b"fn " + name.encode()) + 3,
            ]
            index = Index(current)
            self.assertEqual(
                [r["range"] for r in refs],
                [index.range(n, n + len(name)) for n in sorted(offsets)],
            )
            self.assertEqual(self.worker.symbols.call_count, version)
        with self.assertRaises(ValueError):
            self.change(5, [])
        self.assertIsNone(self.server.docs[URI].sites)
        self.assertEqual(self.references(current, "bar"), [])
        self.assertEqual(self.worker.symbols.call_count, 4)
        self.server.sync("textDocument/didClose", {"textDocument": {"uri": URI}})
        self.open(SOURCE)
        self.assertEqual(len(self.references(SOURCE, "bar")), 3)
        self.assertEqual(self.worker.symbols.call_count, 5)

    def test_rename_always_uses_fresh_preflight(self):
        self.assertEqual(len(self.references(SOURCE, "bar")), 3)
        rows, receipt = inventory(SOURCE)
        report = receipt["projection"]
        function = report["functions"][1]
        positions = sorted(
            [function["start"]]
            + [c["start"] for c in report["calls"] if c["target"] == function["id"]]
        )
        candidate = SOURCE.replace(b"bar", b"qux")
        renamed = {
            "target": "id.bar",
            "name": "bar",
            "replacement": "qux",
            "edits": [{"start": p, "end": p + 3} for p in positions],
            "candidate_sha256": digest(candidate),
        }
        offset = SOURCE.index(b"bar()")
        with (
            patch("actions._resident.regular"),
            patch(
                "navigation._project", side_effect=[report, report, renamed]
            ) as project,
        ):
            self.worker.compiler = Mock()
            self.worker.scratch.is_absolute.return_value = True
            self.worker.scratch.is_dir.return_value = True
            at = Index(SOURCE).position(offset)
            self.assertEqual(
                self.request("prepareRename", position=at)["placeholder"], "bar"
            )
            edit = self.request("rename", position=at, newName="qux")
            self.assertEqual(len(edit["documentChanges"][0]["edits"]), 3)
            self.assertEqual(
                [call.args[3] for call in project.call_args_list],
                ["symbols", "symbols", "rename"],
            )
        self.assertEqual(self.worker.symbols.call_count, 1)

    def test_hostile_symbol_envelopes(self):
        rows, original = inventory(SOURCE)
        self.assertEqual(
            navigation.validate_symbols(SOURCE, rows, original), original["projection"]
        )
        mutations = [
            lambda d: d.__setitem__("operation", "other"),
            lambda d: d.__setitem__("source_sha256", "wrong"),
            lambda d: d["projection"]["calls"][0].__setitem__("caller", "id.bar"),
            lambda d: d["projection"]["functions"][1].__setitem__("name", "baz"),
            lambda d: d["projection"]["calls"][0].__setitem__("start", True),
            lambda d: d["projection"]["functions"][0].__setitem__("start", False),
        ]
        for number, mutate in enumerate(mutations):
            receipt = copy.deepcopy(original)
            mutate(receipt)
            with self.subTest(case=number), self.assertRaises(ValueError):
                navigation.validate_symbols(SOURCE, rows, receipt)


if __name__ == "__main__":
    unittest.main()
