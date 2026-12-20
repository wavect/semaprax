"""Differential policy controls and live checked filesystem evidence."""

import copy
import json
import os
from pathlib import Path
import tempfile
import unittest

import capability_delta as delta
import review
from test_capability_paths import SOURCE, fixture

SPX = os.getenv("SPX")


def compare(old, new, left, right):
    return json.loads(
        delta.compare(
            review.encode(old),
            b"old",
            review.encode(new),
            b"new",
            "sha256:compiler",
            review.encode(left),
            review.encode(right),
        )
    )


class DeltaControls(unittest.TestCase):
    def test_new_and_existing_excess_are_distinct(self):
        old = fixture()
        new = copy.deepcopy(old)
        new["nodes"][0]["calls"].append("unused")
        new["nodes"][0]["body"]["children"].append(dict(kind="call", callee="unused"))
        doc = compare(old, new, {"a": []}, {"a": []})
        row = doc["roots"][0]
        self.assertEqual(row["added"], ["fs.write"])
        self.assertEqual(row["before_excess"], ["fs.read"])
        self.assertEqual(row["new_excess"], ["fs.write"])
        self.assertEqual(row["after"][1]["witness"]["path"], ["a", "unused"])
        changed = compare(old, old, {"a": ["fs.read"]}, {"a": []})["roots"][0]
        self.assertEqual(changed["added"], [])
        self.assertEqual(changed["new_excess"], ["fs.read"])
        self.assertTrue(changed["policy_changed"])
        distinct = compare(
            old, old, {"a": ["filesystem.read"]}, {"a": ["filesystem.read"]}
        )["roots"][0]
        self.assertEqual(distinct["after_excess"], ["fs.read"])

    def test_removed_roots_and_bad_policies(self):
        old, new = fixture(), fixture()
        new["nodes"] = [node for node in new["nodes"] if node["id"] != "a"]
        row = compare(old, new, {"a": []}, {"a": []})["roots"][0]
        self.assertFalse(row["after_present"])
        self.assertEqual(row["removed"], ["fs.read"])
        for raw in (b'{"a":[],"a":[]}', b'{"a":["fs.read","fs.read"]}', b'{"a":[0]}'):
            with self.assertRaises(ValueError):
                delta.policy(raw)
        with self.assertRaises(ValueError):
            compare(old, old, {"a": []}, {"unused": []})


@unittest.skipUnless(SPX, "set SPX for live graph")
class RealDelta(unittest.TestCase):
    def test_checked_operation_and_policy_change(self):
        scratch = os.getenv("TMPDIR")
        if not scratch:
            self.skipTest("set SSD TMPDIR")
        with tempfile.TemporaryDirectory(dir=scratch) as name:
            root = Path(name).resolve()
            before, after = root / "before.spx", root / "after.spx"
            p0, p1 = root / "old.json", root / "new.json"
            before.write_text(SOURCE)
            after.write_text(SOURCE)
            p0.write_text('{"filesystem.run":["fs.read","fs.write"]}')
            p1.write_text('{"filesystem.run":["fs.read"]}')
            wire = delta.generate(Path(SPX), before, after, p0, p1, root)
            row = json.loads(wire)["roots"][0]
            self.assertEqual(row["added"], [])
            self.assertEqual(row["new_excess"], ["fs.write"])
            self.assertTrue(row["policy_changed"])
            self.assertEqual(
                wire, delta.generate(Path(SPX), before, after, p0, p1, root)
            )
