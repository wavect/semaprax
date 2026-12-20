import json
import unittest

from common import CheckedFailure, Completed
from target_cost import replay


class TargetCosts(unittest.TestCase):
    def setUp(self):
        self.rows = {
            "web": ["wasm32", "SPX-J122"],
            "wasm": ["wasm32", "SPX-J122"],
            "oci": ["wasm32", "SPX-J122"],
            "npm": ["wasm32", "SPX-J122"],
            "native": ["native64", None],
        }
        self.doc = {
            "schema": "semaprax.project-targets.v1",
            "scope": "manifest_only",
            "revision": "r",
            "matrix": ["native64"],
            "default": "web",
            "targets": self.rows,
        }

    def check(self, doc, focus=None, status=0):
        wire = json.dumps(doc).encode() + b"\n"
        self.assertEqual(replay(Completed(status, wire, b""), "r", ["native64"], focus), wire)

    def test_inventory_and_focus(self):
        self.check(self.doc)
        for name, row in self.rows.items():
            focused = dict(self.doc, targets={name: row})
            status = int(name != "native")
            self.check(focused, name, status)
            with self.assertRaises(CheckedFailure):
                self.check(focused, name, 1 - status)

    def test_bad_evidence(self):
        for change in (
            {"revision": "stale"},
            {"matrix": None},
            {"scope": "runtime"},
            {"supported": True},
            {"targets": {}},
            {"targets": dict(self.rows, rust=["native64", None])},
            {"targets": dict(self.rows, oci=["native64", None])},
            {"targets": dict(self.rows, oci=["wasm32", None])},
        ):
            with self.subTest(change=change), self.assertRaises(CheckedFailure):
                self.check(dict(self.doc, **change))

    def test_duplicate_keys(self):
        data = json.dumps(self.doc).replace('"web":', '"web":null, "web":').encode() + b"\n"
        with self.assertRaises(CheckedFailure):
            replay(Completed(0, data, b""), "r", ["native64"], None)


if __name__ == "__main__":
    unittest.main()
