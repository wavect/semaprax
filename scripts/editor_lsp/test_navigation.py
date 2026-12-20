"""Inventory and rename validation, plus opt-in live compiler coverage."""

import copy
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import navigation
from actions import _resident
from positions import Index
from projection import digest

SOURCE = b'module demo;\n@id("demo.helper") fn helper() -> i64 { 7 }\n@id("app.main") fn main() -> i64 { helper() }\n'
URI = "file:///demo.spx"
DECL = SOURCE.index(b"helper()")
MAIN = SOURCE.index(b"main()")
CALL = SOURCE.rindex(b"helper()")
SITES = {
    "functions": [
        {"id": "demo.helper", "name": "helper", "start": DECL, "end": DECL + 6},
        {"id": "app.main", "name": "main", "start": MAIN, "end": MAIN + 4},
    ],
    "calls": [
        {"caller": "app.main", "target": "demo.helper", "start": CALL, "end": CALL + 6}
    ],
}


def envelope(op, value):
    return (
        json.dumps(
            {
                "schema": "semaprax.editor-buffer.v1",
                "operation": op,
                "source_sha256": digest(SOURCE),
                "projection": value,
            }
        ).encode()
        + b"\n"
    )


def rename():
    candidate = (
        SOURCE[:DECL]
        + b"compute"
        + SOURCE[DECL + 6 : CALL]
        + b"compute"
        + SOURCE[CALL + 6 :]
    )
    return {
        "target": "demo.helper",
        "name": "helper",
        "replacement": "compute",
        "edits": [{"start": DECL, "end": DECL + 6}, {"start": CALL, "end": CALL + 6}],
        "candidate_sha256": digest(candidate),
    }


class NavigationTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.compiler = self.root / "compiler"
        self.compiler.write_text("fixture")
        self.sites = copy.deepcopy(SITES)
        self.renamed = rename()

    def tearDown(self):
        self.temp.cleanup()

    def invoke(self, argv, source, scratch, budget):
        op = argv[2]
        return 0, envelope(op, self.sites if op == "symbols" else self.renamed)

    def query(self, method, pos=CALL, **params):
        params.update(
            {
                "textDocument": {"uri": URI},
                "position": Index(SOURCE, "utf-16").position(pos),
            }
        )
        with patch.object(_resident, "invoke", side_effect=self.invoke):
            return navigation.answer(
                self.compiler,
                self.root,
                SOURCE,
                "utf-16",
                URI,
                4,
                "textDocument/" + method,
                params,
            )

    def test_navigation_and_complete_rename(self):
        self.assertEqual(len(self.query("documentSymbol")), 2)
        self.assertEqual(
            self.query("definition")["range"], Index(SOURCE).range(DECL, DECL + 6)
        )
        self.assertIn("demo.helper", self.query("hover")["contents"]["value"])
        self.assertEqual(
            len(self.query("references", context={"includeDeclaration": True})), 2
        )
        self.assertEqual(
            len(self.query("references", context={"includeDeclaration": False})), 1
        )
        self.assertEqual(self.query("prepareRename")["placeholder"], "helper")
        result = self.query("rename", newName="compute")
        self.assertEqual(
            result["documentChanges"][0]["textDocument"], {"uri": URI, "version": 4}
        )
        self.assertEqual(len(result["documentChanges"][0]["edits"]), 2)
        self.assertIsNone(self.query("rename", pos=MAIN, newName="compute"))
        self.assertIsNone(self.query("rename", newName="main"))

    def test_hostile_inventory_and_rename_refused(self):
        self.sites["calls"][0]["target"] = "missing"
        self.assertEqual(
            self.query("references", context={"includeDeclaration": True}), []
        )
        self.sites = copy.deepcopy(SITES)
        self.renamed["edits"].pop()
        self.assertIsNone(self.query("rename", newName="compute"))
        self.renamed = rename()
        self.renamed["candidate_sha256"] = "bad"
        self.assertIsNone(self.query("rename", newName="compute"))
        self.sites["functions"][0]["end"] += 1
        self.assertEqual(self.query("documentSymbol"), [])

    @unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
    def test_live(self):
        params = {
            "textDocument": {"uri": URI},
            "position": Index(SOURCE).position(CALL),
            "newName": "compute",
        }
        result = navigation.answer(
            Path(os.environ["SPX"]),
            self.root,
            SOURCE,
            "utf-16",
            URI,
            4,
            "textDocument/rename",
            params,
        )
        self.assertEqual(len(result["documentChanges"][0]["edits"]), 2)


if __name__ == "__main__":
    unittest.main()
