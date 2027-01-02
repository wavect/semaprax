#!/usr/bin/env python3
"""Offline tests for consumer dependency path discovery."""

import json
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from population import discover, paths  # noqa: E402

MANIFEST = """schema = "semaprax.manifest.v1"

[package]
name = "consumer"
version = "0.1.0"

[modules]
entry = "consumer.app"
sources = ["src/app.spx", "src/tests.spx"]
tests = ["consumer.tests"]

[exports]
web = ["consumer.main"]

[dependencies]
acme = "^1.0.0"
acme.math = "^1.0.0"
std.text = "=0.1.0"

[dependency-sources]
acme = "vendor/acme.subject.json"
acme.base = "vendor/acme-base.subject.json"
acme.math = "vendor/acme-math.subject.json"
"""


def subject(package, needs=(), version=3):
    """Subject wire shape; discover leaves digest and report replay to its caller."""
    schema = f"semaprax.offline-semantic-package-subject.v{version}"
    payload = {"schema": schema, "package": package, "version": "1.0.0"}
    if version == 4:
        payload["minimum_compiler"] = "0.15.0"
    payload |= {
        "report": {},
        "dependencies": [{"package": name, "range": "^1.0.0"} for name in needs],
        "capabilities": [],
    }
    size = len(json.dumps(payload, separators=(",", ":")))
    value = {
        "schema": schema,
        "digest": "sha256:" + "0" * 64,
        "bytes": size,
        "payload": payload,
    }
    return json.dumps(value, separators=(",", ":"))


class Paths(unittest.TestCase):
    def test_diamond_direct_and_unrelated(self):
        edges = {"a": ["c", "b"], "b": ["d"], "c": ["d"], "d": [], "x": []}
        self.assertEqual(
            paths(["x", "d", "a"], edges, "d"),
            [["a", "b", "d"], ["a", "c", "d"], ["d"]],
        )
        self.assertEqual(paths(["x"], edges, "d"), [])
        self.assertEqual(paths([], {}, "d"), [])

    def test_cycles_refuse_even_off_the_path(self):
        for edges in (
            {"a": ["b"], "b": ["a"]},
            {"a": ["a"], "b": []},
            {"b": [], "x": ["y"], "y": ["x"]},
        ):
            with self.subTest(edges), self.assertRaisesRegex(ValueError, "cycle"):
                paths(["b"], edges, "b")

    def test_depth_limit(self):
        def chain(size):
            return {f"p{i}": [f"p{i + 1}"] if i + 1 < size else [] for i in range(size)}

        self.assertEqual(paths(["p0"], chain(8), "p7"), [[f"p{i}" for i in range(8)]])
        with self.assertRaisesRegex(ValueError, "depth"):
            paths(["p0"], chain(9), "p8")

    def test_path_and_node_limits(self):
        def layers(count):
            # Two packages per layer give 2 ** count paths to the target.
            edges = {"t": []}
            below = ["t"]
            for i in range(count):
                edges |= {f"a{i}": below, f"b{i}": below}
                below = [f"a{i}", f"b{i}"]
            return below, edges

        self.assertEqual(len(paths(*layers(6), "t")), 64)
        with self.assertRaisesRegex(ValueError, "dependency paths"):
            paths(*layers(7), "t")
        nodes = {f"n{i}": [] for i in range(64)}
        self.assertEqual(paths(["n0"], nodes, "n0"), [["n0"]])
        with self.assertRaisesRegex(ValueError, "64 packages"):
            paths(["n0"], nodes | {"extra": []}, "n0")

    def test_incomplete_or_duplicate_graph(self):
        for roots, edges in (
            (["a"], {}),
            (["a"], {"a": ["b"]}),
            (["a", "a"], {"a": []}),
        ):
            with self.subTest(edges), self.assertRaises(ValueError):
                paths(roots, edges, "a")


class Discover(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name).resolve() / "consumer"
        (self.root / "vendor").mkdir(parents=True)
        self.manifest = self.root / "semaprax.toml"
        self.manifest.write_text(MANIFEST)
        self.base = self.root / "vendor/acme-base.subject.json"
        self.base.write_text(subject("acme.base"))
        (self.root / "vendor/acme.subject.json").write_text(
            subject("acme", ["acme.base", "acme.math"])
        )
        (self.root / "vendor/acme-math.subject.json").write_text(
            subject("acme.math", ["acme.base"], version=4)
        )

    def refuses(self, message):
        with self.assertRaisesRegex(ValueError, message):
            discover(self.root, "acme.base")

    def test_direct_transitive_and_unrelated(self):
        self.assertEqual(
            discover(self.root, "acme.base"),
            [
                ["acme", "acme.base"],
                ["acme", "acme.math", "acme.base"],
                ["acme.math", "acme.base"],
            ],
        )
        self.assertEqual(
            discover(self.root, "acme.math"), [["acme", "acme.math"], ["acme.math"]]
        )
        self.assertEqual(discover(self.root, "other.package"), [])

    def test_nested_producer_uses_direct_edges(self):
        # A reviewed v6 object table includes the transitive leaf. Discovery
        # must not mistake it for a second direct dependency of acme.
        data = json.loads(subject("acme", ["acme.math"], version=6))
        data["payload"].update(
            inputs=[{"package": "acme.base"}, {"package": "acme.math"}],
            objects=[subject("acme.base"), {"manifest": "", "sources": []}],
        )
        (self.root / "vendor/acme.subject.json").write_text(json.dumps(data))
        self.assertEqual(
            discover(self.root, "acme.base"),
            [["acme", "acme.math", "acme.base"], ["acme.math", "acme.base"]],
        )

    def test_project_without_dependencies(self):
        self.manifest.write_text(MANIFEST.partition("\n[dependencies]")[0])
        self.assertEqual(discover(self.root, "acme.base"), [])

    def test_manifest_refusals(self):
        row = 'acme.base = "vendor/acme-base.subject.json"\n'
        for text, message in (
            (MANIFEST + '\n[test-dependencies]\nacme.kit = "^1.0.0"\n', "test depend"),
            (MANIFEST.replace(row, ""), "no package acme.base"),
            (MANIFEST.replace(row, row * 2), "duplicate manifest key"),
            (MANIFEST.replace("manifest.v1", "manifest.v9"), "unsupported manifest"),
            (MANIFEST.replace("[dependencies]", " [dependencies]"), "not canonical"),
        ):
            with self.subTest(message):
                self.manifest.write_text(text)
                self.refuses(message)

    def test_unsafe_paths(self):
        for path in ("../out.json", "/out.json", "vendor//a.json", "./a.json"):
            with self.subTest(path):
                self.manifest.write_text(
                    MANIFEST.replace("vendor/acme-base.subject.json", path)
                )
                self.refuses("canonical relative path")

    def test_symlinked_file_and_directory(self):
        outside = self.root.parent / "outside"
        (self.root / "vendor").rename(outside)
        (self.root / "vendor").symlink_to(outside, target_is_directory=True)
        self.refuses("cannot read")
        (self.root / "vendor").unlink()
        outside.rename(self.root / "vendor")
        target = self.root.parent / "base.json"
        self.base.rename(target)
        self.base.symlink_to(target)
        self.refuses("cannot read")

    def test_subject_refusals(self):
        for text, message in (
            (subject("acme.other"), "does not describe"),
            (subject("acme.base", version=5), "unsupported package subject"),
            (subject("acme.base", version=6), "unsupported package subject"),
            (subject("acme.base", ["acme"]), "cycle"),
            (subject("acme.base", ["acme.gone"]), "no package acme.gone"),
            ('{"schema":1,"schema":2}', "duplicate JSON key"),
            ("{", "Expecting"),
        ):
            with self.subTest(message):
                self.base.write_text(text)
                self.refuses(message)


if __name__ == "__main__":
    unittest.main()
