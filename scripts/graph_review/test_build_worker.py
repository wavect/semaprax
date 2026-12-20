"""Cargo output selection with multiple stale builds in a private target."""

import json
from pathlib import Path
import tempfile
import unittest

import build_worker as builder


class Selection(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name).resolve()
        deps = self.root / "debug" / "deps"
        deps.mkdir(parents=True)
        self.files = {c: deps / f"lib{c}-abc.rlib" for c in builder.CRATES}
        self.files["semaprax"] = self.root / "debug/libsemaprax.rlib"
        for path in self.files.values():
            path.touch()
        (deps / "libserde-stale.rlib").touch()
        self.rows = [
            dict(
                reason="compiler-artifact",
                target=dict(name=c, kind=["lib"]),
                filenames=[str(p), str(p.with_suffix(".rmeta"))],
            )
            for c, p in self.files.items()
        ]
        self.done = dict(reason="build-finished", success=True)

    def select(self, *rows):
        return builder.artifacts(map(json.dumps, rows), self.root)

    def test_exact_cargo_inventory(self):
        self.assertEqual(self.select(*self.rows, self.done), self.files)

    def test_failed_duplicate_missing_or_late(self):
        for rows in [
            self.rows,
            self.rows[1:] + [self.done],
            self.rows + [self.rows[1], self.done],
            self.rows + [self.done, self.rows[0]],
            self.rows + [dict(self.done, success=False)],
        ]:
            with self.assertRaises(ValueError):
                self.select(*rows)

    def test_missing_or_symlink(self):
        self.files["serde"].unlink()
        with self.assertRaises(ValueError):
            self.select(*self.rows, self.done)
        self.files["serde"].symlink_to(self.files["sha2"])
        with self.assertRaises(ValueError):
            self.select(*self.rows, self.done)
