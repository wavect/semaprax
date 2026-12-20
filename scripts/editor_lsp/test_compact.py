"""Compact outline preserves identifiers, UTF-8 bytes and the complete row budget."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from test_outline import SOURCE, envelope
import compact
import outline
from projection import digest


class Compact(unittest.TestCase):
    def test_exact_budget_parent_subtree_and_refusal(self):
        rows = outline.validate(SOURCE, envelope())
        raw = compact.encode(SOURCE, rows, 1024)
        self.assertEqual(raw, compact.encode(SOURCE, rows, len(raw)))
        self.assertEqual(raw[-1:], b"\n")
        schema, sha, owner, flat = json.loads(raw)
        self.assertEqual(
            (schema, sha, owner), ("semaprax.compact-outline.v1", digest(SOURCE), None)
        )
        self.assertEqual([r[0] for r in flat], [-1, 0, -1])
        _, _, parent, subtree = json.loads(
            compact.encode(SOURCE, rows, 1024, "field.id")
        )
        self.assertEqual(parent, "record.account")
        self.assertEqual(subtree, [[-1, *flat[1][1:]]])
        for budget in (True, len(raw) - 1, compact.LIMIT + 1):
            with self.assertRaises(ValueError):
                compact.encode(SOURCE, rows, budget)
        with self.assertRaises(ValueError):
            compact.encode(SOURCE, rows, 1024, "field")
        with self.assertRaises(ValueError):
            compact.encode(SOURCE, rows + rows, 1024, "field.id")

    @unittest.skipUnless(os.environ.get("SPX"), "SPX required")
    def test_live_subtree_and_stale_identity(self):
        source = (
            'module demo;\n// 🌿\n@id("app.main") fn main() -> i64 { 0 }\n'.encode()
        )
        with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as tmp:
            args = [
                sys.executable,
                "-I",
                "-B",
                str(Path(compact.__file__)),
                "--compiler",
                os.environ["SPX"],
                "--scratch",
                tmp,
                "--max-bytes",
                "512",
                "--id",
            ]
            raw = subprocess.check_output(args + ["app.main"], input=source)
            row = json.loads(raw)[3][0]
            self.assertEqual(source[row[6] : row[7]], b"main")
            bad = subprocess.run(args + ["stale"], input=source, capture_output=True)
            self.assertEqual((bad.returncode, bad.stdout), (1, b""))
