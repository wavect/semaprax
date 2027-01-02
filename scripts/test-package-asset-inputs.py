#!/usr/bin/env python3
"""Adversarial input coverage for package asset ingestion."""

import hashlib
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent / "package_proposals"))
from assets import read_assets


SCHEMA = "semaprax.package-assets.v1"


def entry(name, filename, data):
    return {
        "name": name,
        "file": filename,
        "bytes": len(data),
        "sha256": "sha256:" + hashlib.sha256(data).hexdigest(),
    }


class AssetInputTests(unittest.TestCase):
    def setUp(self):
        # The caller selects an external-SSD TMPDIR; never silently use /tmp.
        self.tmp = tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"])
        self.addCleanup(self.tmp.cleanup)
        self.project = Path(self.tmp.name)
        self.root = self.project / "assets"
        self.root.mkdir()

    def manifest(self, entries, **extra):
        document = {"schema": SCHEMA, "assets": entries, **extra}
        (self.project / "assets.json").write_text(
            json.dumps(document), encoding="utf-8"
        )

    def put(self, name, filename, data):
        (self.root / filename).write_bytes(data)
        return entry(name, filename, data)

    def rejected(self):
        with self.assertRaises((ValueError, OSError)):
            read_assets(self.project)

    def test_inert_filenames_and_size_boundaries(self):
        files = [
            ("a", "$(touch nope); [data].txt", b""),
            ("b", "space and 'quotes'.dat", b"x" * 4096),
            ("c", "z" * 128, b"y" * 4096),
        ]
        self.manifest([self.put(*item) for item in files])
        self.assertEqual(
            read_assets(self.project), {name: data for name, _, data in files}
        )
        self.assertFalse((self.project / "nope").exists())

    def test_entry_count_boundaries(self):
        self.manifest([])
        self.rejected()
        entries = [self.put(f"a{i:02}", f"file{i:02}", b"") for i in range(16)]
        self.manifest(entries)
        self.assertEqual(len(read_assets(self.project)), 16)
        entries.append(self.put("a16", "file16", b""))
        self.manifest(entries)
        self.rejected()

    def test_schema_and_field_validation(self):
        good = self.put("logo", "image.dat", b"abc")
        for document in (
            {},
            {"schema": "other", "assets": [good]},
            {"schema": SCHEMA, "assets": {}},
            {"schema": SCHEMA, "assets": [good], "extra": 1},
            {"schema": SCHEMA, "assets": [{**good, "extra": 1}]},
            {
                "schema": SCHEMA,
                "assets": [{k: v for k, v in good.items() if k != "bytes"}],
            },
            {"schema": SCHEMA, "assets": [None]},
        ):
            with self.subTest(document=document):
                (self.project / "assets.json").write_text(
                    json.dumps(document), encoding="utf-8"
                )
                self.rejected()
        for raw in (b"{", b"\xff", b'{"schema":1,"schema":2,"assets":[]}'):
            with self.subTest(raw=raw):
                (self.project / "assets.json").write_bytes(raw)
                self.rejected()

    def test_bad_lengths_and_digests(self):
        good = self.put("logo", "image.dat", b"abc")
        for field, value in (
            ("bytes", True),
            ("bytes", -1),
            ("bytes", 2),
            ("bytes", "3"),
            ("sha256", "sha256:" + "0" * 64),
            ("sha256", good["sha256"].upper()),
            ("sha256", "abc"),
            ("sha256", None),
        ):
            with self.subTest(field=field, value=value):
                self.manifest([{**good, field: value}])
                self.rejected()

    def test_names_and_order(self):
        good = self.put("a", "one", b"1")
        for name in ("", "A", "1a", "a-b", "a/b", "a" * 33, "é", None):
            with self.subTest(name=name):
                self.manifest([{**good, "name": name}])
                self.rejected()
        other = self.put("b", "two", b"2")
        for entries in ([other, good], [good, good], [good, {**other, "name": "a"}]):
            with self.subTest(entries=entries):
                self.manifest(entries)
                self.rejected()

    def test_file_names_and_duplicates(self):
        good = self.put("a", "one", b"1")
        for filename in (
            "",
            ".hidden",
            ".",
            "..",
            "../one",
            "/etc/passwd",
            "dir/file",
            "dir\\file",
            "a:b",
            "trailing ",
            "trailing.",
            "line\nfeed",
            "nul\u0000byte",
            "a" * 129,
            "e\u0301",
        ):
            with self.subTest(filename=filename):
                self.manifest([{**good, "file": filename}])
                self.rejected()
        for filename in ("one", "ONE"):
            with self.subTest(filename=filename):
                self.manifest([good, {**good, "name": "b", "file": filename}])
                self.rejected()

    def test_missing_extra_and_nonregular_objects(self):
        good = self.put("a", "one", b"1")
        self.manifest([good])
        (self.root / "extra").write_bytes(b"")
        self.rejected()
        (self.root / "extra").unlink()
        (self.root / "one").unlink()
        self.rejected()
        (self.root / "one").mkdir()
        self.rejected()
        (self.root / "one").rmdir()
        outside = self.project / "outside"
        outside.write_bytes(b"1")
        (self.root / "one").symlink_to(outside)
        self.rejected()
        (self.root / "one").unlink()
        os.link(outside, self.root / "one")
        self.rejected()

    def test_manifest_and_root_links(self):
        good = self.put("a", "one", b"1")
        self.manifest([good])
        manifest = self.project / "assets.json"
        external_manifest = self.project / "other.json"
        manifest.rename(external_manifest)
        manifest.symlink_to(external_manifest)
        self.rejected()
        manifest.unlink()
        external_manifest.rename(manifest)
        actual_root = self.project / "actual-assets"
        self.root.rename(actual_root)
        self.root.symlink_to(actual_root, target_is_directory=True)
        self.rejected()

    def test_individual_and_aggregate_limits(self):
        self.manifest([self.put("a", "one", b"x" * 4097)])
        self.rejected()
        (self.root / "one").unlink()
        entries = [
            self.put("a", "one", b"x" * 4096),
            self.put("b", "two", b"y" * 4096),
            self.put("c", "three", b"z"),
        ]
        self.manifest(entries)
        self.rejected()


if __name__ == "__main__":
    unittest.main()
