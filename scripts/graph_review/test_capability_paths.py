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

    def test_declaration_and_host_identity_collisions(self):
        for kind in ("record", "field", "variant", "variant_case", "case_field"):
            for reverse in (False, True):
                g = fixture()
                g["nodes"].append(dict(kind=kind, id="a"))
                if reverse:
                    g["nodes"].reverse()
                with (
                    self.subTest(kind=kind, reverse=reverse),
                    self.assertRaisesRegex(
                        ValueError, "duplicate declaration identity"
                    ),
                ):
                    project(g, ["a"])
        g = fixture()
        g["nodes"][3]["body"]["second"] = dict(
            kind="host_command_call", id="read", operation="core.host.file-write-new"
        )
        with self.assertRaisesRegex(ValueError, "duplicate host expression"):
            project(g, ["a"])
        g = fixture()
        g["filesystem"]["calls"].append(
            dict(
                function="d",
                expression="read",
                operation="core.host.file-write-new",
                effect="fs.write",
            )
        )
        with self.assertRaisesRegex(ValueError, "duplicate filesystem fact"):
            project(g, ["a"])

    def test_projection_matches_path_ranking_oracle(self):
        g = fixture()
        # Two sites for the same effect at one function test operation/expression
        # ordering separately from breadth-first path ordering.
        node = g["nodes"][3]
        node["body"]["another"] = dict(
            kind="host_command_call", id="aaa", operation="core.host.file-read"
        )
        g["filesystem"]["calls"].append(
            dict(
                function="d",
                expression="aaa",
                operation="core.host.file-read",
                effect="fs.read",
            )
        )
        by_name = {n["id"]: n for n in g["nodes"]}
        sites = g["filesystem"]["calls"]
        for root in by_name:
            pending = [[root]]
            candidates = []
            while pending:
                path = pending.pop()
                name = path[-1]
                for site in sites:
                    if site["function"] == name:
                        candidates.append(
                            (
                                len(path),
                                path,
                                name,
                                site["operation"],
                                site["expression"],
                                site["effect"],
                            )
                        )
                for target in by_name[name]["calls"]:
                    if target not in path:
                        pending.append(path + [target])
            expected = {}
            for length, path, name, operation, expression, effect in sorted(candidates):
                expected.setdefault(
                    effect,
                    dict(
                        path=path,
                        function=name,
                        operation=operation,
                        expression=expression,
                    ),
                )
            actual = project(g, [root])["roots"][0]["capabilities"]
            self.assertEqual(
                actual, [dict(effect=k, witness=expected[k]) for k in sorted(expected)]
            )

    def test_depth_limit_checked_after_early_witness(self):
        g = fixture()
        g["nodes"] = [
            function(
                "n" + str(i), *(["n" + str(i + 1)] if i < review.MAX_DEPTH else [])
            )
            for i in range(review.MAX_DEPTH + 1)
        ]
        for node in g["nodes"]:
            node["body"]["children"] = [
                dict(kind="call", callee=c) for c in node["calls"]
            ]
        g["nodes"][0]["body"]["host"] = dict(
            id="early", kind="host_command_call", operation="core.host.file-read"
        )
        g["filesystem"]["calls"] = [
            dict(
                function="n0",
                expression="early",
                operation="core.host.file-read",
                effect="fs.read",
            )
        ]
        with self.assertRaisesRegex(ValueError, "call path exceeds limit"):
            project(g, ["n0"])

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
