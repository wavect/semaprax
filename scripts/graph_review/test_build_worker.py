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

    def test_companions_select_the_direct_dependency(self):
        rows = list(self.rows)
        for crate in builder.CLI_CRATES[len(builder.CRATES) :]:
            lib = self.root / "debug/deps" / f"lib{crate}-123.rlib"
            lib.touch()
            rows.append(
                dict(
                    reason="compiler-artifact",
                    target=dict(name=crate, kind=["lib"]),
                    filenames=[str(lib)],
                    package_id=f"registry+mock#{crate}@0.4.3",
                )
            )
        direct = next(item for item in rows if item["target"]["name"] == "getrandom")
        other = dict(direct, package_id="registry+mock#getrandom@0.2.17")

        def select(items):
            return builder.artifacts(
                map(json.dumps, [other, *items, self.done]), self.root, companions=True
            )

        self.assertEqual(set(select(rows)), set(builder.CLI_CRATES))
        for bad in ([item for item in rows if item is not direct], [*rows, direct]):
            with self.assertRaises(ValueError):
                select(bad)

    def test_build_paths_and_flags(self):
        output = self.root / "worker"
        self.assertEqual(builder.destinations(output, False), {"worker": output})
        self.assertNotIn("-Cpasses=default<O1>", builder.library_flags(False))
        self.assertIn("-Coverflow-checks=on", builder.library_flags(True))
        cli = self.root / "semaprax"
        with self.assertRaises(ValueError):
            builder.destinations(cli, True)
        with self.assertRaises(ValueError):
            builder.destinations(self.root / "Semaprax", True)
        cli.write_bytes(b"existing")
        with self.assertRaises(ValueError):
            builder.destinations(output, True)
        self.assertEqual(cli.read_bytes(), b"existing")
