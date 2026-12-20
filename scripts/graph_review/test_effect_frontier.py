"""Controls for effect frontier graph traversal and live replay."""

import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import effect_frontier as frontier
import review
from test_review import function, graph

SPX = os.getenv("SPX")


def fixture():
    g = graph(
        function("leaf", "left"),
        function("left", "leaf"),
        function("right", "leaf"),
        function("root", "left", "right"),
        function("outer", "root"),
        function("unrelated"),
    )
    g["permits"] = ["network.read.extra"]
    for node in g["nodes"]:
        node["body"] = {
            "kind": "block",
            "children": [{"kind": "call", "callee": c} for c in node["calls"]],
        }
    return g


def project(g, target="leaf", effect="network.read"):
    return frontier.project(
        review.encode(g), b"source", "sha256:compiler", target, effect, {}
    )


class FrontierControls(unittest.TestCase):
    def test_cycle_diamond_and_shortest_deterministic_paths(self):
        g = fixture()
        report = project(g)
        rows = {r["id"]: r["path"] for r in report["needs_effect"]}
        self.assertEqual(rows["root"], ["leaf", "left", "root"])
        self.assertEqual(rows["outer"], ["leaf", "left", "root", "outer"])
        self.assertNotIn("unrelated", rows)
        self.assertTrue(report["missing_module_permit"])
        self.assertEqual(report, project(g))

    def test_stop_and_exact_effect(self):
        g = fixture()
        next(n for n in g["nodes"] if n["id"] == "left")["effects"] = ["network.read"]
        next(n for n in g["nodes"] if n["id"] == "right")["effects"] = [
            "network.read.extra"
        ]
        report = project(g)
        self.assertEqual([x["id"] for x in report["already_covered"]], ["left"])
        self.assertIn("root", [x["id"] for x in report["needs_effect"]])
        self.assertEqual(
            next(x["path"] for x in report["needs_effect"] if x["id"] == "root"),
            ["leaf", "right", "root"],
        )
        g["permits"].append("network.read")
        self.assertFalse(project(g)["missing_module_permit"])

    def test_only_plain_places_and_no_builtin_shadowing(self):
        g = fixture()
        place = {"kind": "place", "place": {"root": "x", "projections": []}}
        g["nodes"][-1]["body"] = place
        self.assertTrue(project(g)["needs_effect"])
        with self.assertRaises(ValueError):
            frontier.paths.checked_graph(review.encode(g), b"source", "sha256:compiler")
        place["place"]["projections"] = [{"kind": "field", "name": "y"}]
        with self.assertRaises(ValueError):
            project(g)
        g = fixture()
        g["nodes"].append(function("core.bytes.len"))
        with self.assertRaises(ValueError):
            project(g)

    def test_work_and_token_limits(self):
        with patch.object(frontier, "MAX_WORK", 1), self.assertRaises(ValueError):
            project(fixture())
        with self.assertRaises(ValueError):
            project(fixture(), effect="network." + "a" * 1024)
        g = fixture()
        g["nodes"][0]["calls"] = ["unresolved"]
        with self.assertRaises(ValueError):
            project(g)

    def test_unknown_ambiguous_and_unsupported_refuse(self):
        g = fixture()
        with self.assertRaises(ValueError):
            project(g, "unknown")
        with self.assertRaises(ValueError):
            project(g, effect="read")
        g["nodes"].append(function("leaf"))
        with self.assertRaises(ValueError):
            project(g)
        g = fixture()
        g["nodes"].append({"kind": "import", "id": "foreign"})
        with self.assertRaises(ValueError):
            project(g)


@unittest.skipUnless(SPX, "set SPX for live graph")
class LiveFrontier(unittest.TestCase):
    def test_live_and_receipt(self):
        scratch = os.getenv("TMPDIR")
        if not scratch:
            self.skipTest("set SSD TMPDIR")
        with tempfile.TemporaryDirectory(dir=scratch) as name:
            root = Path(name).resolve()
            source = root / "source.spx"
            source.write_text("""module probe;
permit { network.read }
@id("lib.leaf") fn leaf(x: i64) -> i64 { x }
@id("lib.left") fn left(x: i64) -> i64 { leaf(x) }
@id("lib.right") fn right(x: i64) -> i64 uses { network.read } { leaf(x) }
@id("lib.root") fn root(x: i64) -> i64 uses { network.read } { left(right(x)) }
@id("app.main") fn main() -> i64 { 0 }
""")
            args = (Path(SPX), source, "lib.leaf", "network.read", root)
            wire = frontier.generate(*args)
            report = json.loads(wire)
            self.assertEqual(
                [x["id"] for x in report["needs_effect"]], ["lib.leaf", "lib.left"]
            )
            self.assertEqual(
                [x["id"] for x in report["already_covered"]], ["lib.right", "lib.root"]
            )
            compact = json.loads(frontier.generate(*args, compact=True, verify=wire))
            self.assertEqual(compact["full_report"], review.digest(wire))
            with self.assertRaises(ValueError):
                frontier.generate(*args, verify=b"stale")
            with self.assertRaises(ValueError):
                frontier.generate(*args, compact=True, max_bytes=1)
            fs_args = (Path(SPX), source, "lib.leaf", "fs.read", root)
            with self.assertRaises(ValueError):
                frontier.generate(*fs_args, verify=wire)
            fs = json.loads(frontier.generate(*fs_args))
            self.assertTrue(fs["missing_module_permit"])
            self.assertEqual(len(fs["needs_effect"]), 4)
