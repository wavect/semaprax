"""Static filesystem capability paths and compiler replay controls."""

import copy
import json
import os
import subprocess
import sys
from pathlib import Path
import tempfile
import unittest

import capability_paths as paths
import review
from test_review import function, graph

SPX = os.getenv("SPX")


def fixture():
    g = graph(
        function("a", "c", "b"),
        function("b", "d"),
        function("c", "d"),
        function("d", "b"),
        function("unused"),
    )
    for node in g["nodes"]:
        node["body"]["children"] = [
            dict(kind="call", callee=callee) for callee in node["calls"]
        ]
    g["schema"] = "semaprax.graph.v41"
    g["permits"] = ["fs.read", "fs.write"]
    sites = [
        ("d", "read", "core.host.file-read", "fs.read"),
        ("unused", "write", "core.host.file-write-new", "fs.write"),
    ]
    for name, expr, op, _ in sites:
        node = next(n for n in g["nodes"] if n["id"] == name)
        node["body"]["host"] = dict(
            id=expr, kind="host_command_call", operation=op, args=[]
        )
    g["filesystem"] = dict(
        schema="semaprax.filesystem.v1",
        calls=[
            dict(function=name, expression=expr, operation=op, effect=effect)
            for name, expr, op, effect in sites
        ],
    )
    return g


def project(g, roots):
    return paths.project(review.encode(g), b"source", "sha256:compiler", roots)


class PathControls(unittest.TestCase):
    def test_pure_builtin_leaf_and_collision(self):
        g = fixture()
        node = g["nodes"][0]
        node["calls"].append("core.bytes.len")
        node["body"]["children"].append(dict(kind="call", callee="core.bytes.len"))
        self.assertEqual(
            project(g, ["a"])["roots"][0]["capabilities"][0]["effect"], "fs.read"
        )
        for colliding in (
            function("core.bytes.len"),
            dict(kind="record", id="core.bytes.len"),
        ):
            bad = copy.deepcopy(g)
            bad["nodes"].append(colliding)
            with self.assertRaisesRegex(ValueError, "builtin identity collision"):
                project(bad, ["a"])

    def test_diamond_cycle_and_disconnected_site(self):
        report = project(fixture(), ["a", "unused"])
        a, unused = report["roots"]
        self.assertEqual(a["capabilities"][0]["effect"], "fs.read")
        self.assertEqual(a["capabilities"][0]["witness"]["path"], ["a", "b", "d"])
        self.assertEqual(unused["capabilities"][0]["effect"], "fs.write")
        self.assertEqual(a["declared"], [])

    def test_host_facts_and_opaque_calls_refuse(self):
        for mutation in (
            "schema",
            "missing",
            "duplicate",
            "wrong_effect",
            "unknown_op",
            "dynamic",
            "unknown_kind",
            "missing_call",
            "owner",
        ):
            bad = fixture()
            if mutation == "schema":
                bad["schema"] = "semaprax.graph.v42"
            elif mutation == "missing":
                bad["filesystem"]["calls"].pop()
            elif mutation == "duplicate":
                bad["filesystem"]["calls"].append(
                    copy.deepcopy(bad["filesystem"]["calls"][0])
                )
            elif mutation == "wrong_effect":
                bad["filesystem"]["calls"][0]["effect"] = "fs.write"
            elif mutation == "unknown_op":
                bad["nodes"][3]["body"]["host"]["operation"] = "core.host.unrecognized"
            elif mutation == "dynamic":
                bad["nodes"][0]["body"] = dict(kind="invoke")
            elif mutation == "unknown_kind":
                bad["nodes"][0]["body"] = dict(kind="future_opaque_expression")
            elif mutation == "missing_call":
                bad["nodes"][0]["calls"].append("missing")
            else:
                bad["filesystem"]["calls"][0]["function"] = "missing"
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                project(bad, ["a"])
        with self.assertRaises(ValueError):
            project(fixture(), ["missing"])
        with self.assertRaises(ValueError):
            paths.roots_bytes(b'["a","a"]')


SOURCE = """module filesystem.graph;
permit { fs.read, fs.write }
@id("filesystem.main") fn main()->i64 { 0 }
@id("filesystem.leaf") fn leaf()->bool uses { fs.read, fs.write } {
    let path=[97u8];
    let data=file_read(array_as_slice(path),1usize,8usize);
    file_write_new(array_as_slice(path),1usize,bytes_as_slice(data),byte_len(bytes_as_slice(data)))==0usize
}
@id("filesystem.run") fn run()->bool uses { fs.read, fs.write } { leaf() }
"""


@unittest.skipUnless(SPX, "set SPX for live graph")
class RealGraph(unittest.TestCase):
    def test_filesystem_checked_witness_and_replay(self):
        scratch = os.getenv("TMPDIR")
        if not scratch:
            self.skipTest("set SSD TMPDIR")
        with tempfile.TemporaryDirectory(dir=scratch) as name:
            root = Path(name).resolve()
            source, roots = root / "input.spx", root / "roots.json"
            source.write_text(SOURCE)
            roots.write_text('["filesystem.run","filesystem.main"]\n')
            first = paths.generate(Path(SPX), source, roots, root)
            report = json.loads(first)
            self.assertEqual(
                report["schema"], "semaprax.filesystem-capability-paths.v1"
            )
            results = {r["id"]: r for r in report["roots"]}
            self.assertEqual(
                [r["effect"] for r in results["filesystem.run"]["capabilities"]],
                ["fs.read", "fs.write"],
            )
            for item in results["filesystem.run"]["capabilities"]:
                self.assertEqual(
                    item["witness"]["path"], ["filesystem.run", "filesystem.leaf"]
                )
            self.assertEqual(results["filesystem.main"]["capabilities"], [])
            self.assertEqual(first, paths.generate(Path(SPX), source, roots, root))
            receipt = root / "receipt.json"
            receipt.write_bytes(first)
            command = [
                sys.executable,
                "-I",
                "-B",
                str(Path(paths.__file__).resolve()),
                "--compiler",
                SPX,
                "--source",
                str(source),
                "--roots",
                str(roots),
                "--scratch",
                str(root),
                "--verify",
                str(receipt),
            ]
            verified = subprocess.run(command, capture_output=True, timeout=180)
            self.assertEqual(verified.returncode, 0, verified.stderr)
            self.assertEqual(verified.stdout, first)
            roots.write_text('["filesystem.run"]\n')
            stale = subprocess.run(command, capture_output=True, timeout=180)
            self.assertNotEqual(stale.returncode, 0)
            self.assertEqual(stale.stdout, b"")
            self.assertIn(b"stale receipt", stale.stderr)
