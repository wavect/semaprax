"""Exact checked capability tokens, relations and frozen-v1 controls."""

import json
import os
from pathlib import Path
import tempfile
import unittest
import inventory
import compare

SPX = os.getenv("SPX")


def graph(*nodes, permits=()):
    return review.encode(
        {
            "schema": "semaprax.graph.v23",
            "view": {"kind": "module"},
            "revision": "sha256:" + "a" * 64,
            "permits": list(permits),
            "nodes": list(nodes),
        }
    )


review = inventory.review


class Model(unittest.TestCase):
    def test_exact_distinct_tokens_and_interface_authority(self):
        interface = {
            "kind": "interface",
            "id": "host",
            "persistent": True,
            "permits": ["filesystem.read"],
            "imports": ["host.get"],
        }
        imp = {
            "kind": "import",
            "id": "host.get",
            "persistent": True,
            "owner": "host",
            "effects": ["fs.read"],
            "required_authority": ["fs.read"],
        }
        fn = {
            "kind": "function",
            "id": "main",
            "persistent": True,
            "effects": ["fs.read", "filesystem.read"],
        }
        doc = json.loads(
            inventory.build(
                graph(interface, imp, fn, permits=["fs.read", "filesystem.read"]),
                b"x",
                "compiler",
            )
        )
        self.assertEqual(doc["module_permits"], ["filesystem.read", "fs.read"])
        self.assertTrue(doc["complete"])
        rows = {r["id"]: r for r in doc["entries"]}
        self.assertEqual(rows["host"]["permits"], ["filesystem.read"])
        self.assertEqual(rows["host.get"]["required_authority"], ["fs.read"])
        self.assertEqual(rows["main"]["effects"], ["filesystem.read", "fs.read"])

    def test_unknown_and_malformed_are_never_silent(self):
        node = {"kind": "new_callable", "id": "new"}
        doc = json.loads(
            inventory.build(graph(node, permits=["audit.write"]), b"x", "compiler")
        )
        self.assertFalse(doc["complete"])
        self.assertEqual(doc["unexamined_kinds"], ["new_callable"])
        bad = {
            "kind": "import",
            "id": "get",
            "persistent": True,
            "owner": "missing",
            "effects": [],
            "required_authority": [],
        }
        with self.assertRaises(ValueError):
            inventory.build(graph(bad), b"x", "compiler")
        with self.assertRaises(ValueError):
            inventory.build(b'{"schema":"a","schema":"b"}', b"x", "compiler")


@unittest.skipUnless(SPX, "set SPX for checked comparison")
class Live(unittest.TestCase):
    def test_v1_refusal_and_exact_tokens(self):
        with tempfile.TemporaryDirectory() as work:
            report = compare.run(Path(SPX), Path(work).resolve())
        cases = {row["case"]: row for row in report["cases"]}
        self.assertEqual(cases["fs_builtin"]["v1"]["exit"], 1)
        self.assertEqual(cases["filesystem"]["v1"]["exit"], 0)
        self.assertEqual(cases["both"]["v1"]["exit"], 1)
        self.assertEqual(cases["unknown"]["v1"]["exit"], 1)
