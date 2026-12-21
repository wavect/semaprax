"""Real CLI regressions for compact formatting (SPX and SPX_SCRATCH required)."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

SOURCE = b"""// preserve // and spacing
module probe;

@id("app.text")
fn text() -> string
{
    "literal // spaces \\n escaped"
}

@id("app.main")
fn main() -> i64
{
    42
}
// end comment
"""


class CompactFmtTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        compiler = os.environ.get("SPX")
        scratch = os.environ.get("SPX_SCRATCH")
        if not compiler or not scratch:
            raise unittest.SkipTest("set SPX and SPX_SCRATCH to absolute paths")
        cls.compiler = Path(compiler)
        cls.scratch = Path(scratch)
        if not cls.compiler.is_absolute() or not cls.scratch.is_absolute():
            raise ValueError("SPX and SPX_SCRATCH must be absolute")

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(dir=self.scratch)
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.file = self.root / "probe.spx"

    def cli(self, *args):
        return subprocess.run(
            [self.compiler, "fmt", *map(str, args)],
            cwd=self.root,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=30,
        )

    def test_literals_comments_and_roundtrip(self):
        self.file.write_bytes(SOURCE)
        self.assertEqual(self.cli(self.file).returncode, 0)
        original = self.file.read_bytes()
        result = self.cli("--compact", self.file)
        self.assertEqual(result.returncode, 0, result.stderr)
        dense = self.file.read_bytes()
        self.assertIn(b'"literal // spaces \\n escaped"', dense)
        self.assertIn(b"// preserve // and spacing", dense)
        self.assertIn(b"// end comment", dense)
        self.assertEqual(self.cli("--compact", self.file, "--check").returncode, 0)
        self.assertEqual(self.file.read_bytes(), dense)
        self.assertEqual(self.cli(self.file).returncode, 0)
        self.assertEqual(self.file.read_bytes(), original)

    def test_check_json_and_edits_are_read_only(self):
        source = (Path(__file__).parent / "cases" / "clip.spx").read_bytes()
        self.file.write_bytes(source)
        for flag, schema in (
            ("--json", "semaprax.fmt-check.v1"),
            ("--edits", "semaprax.fmt-edits.v1"),
        ):
            result = self.cli("--compact", self.file, "--check", flag)
            self.assertEqual(result.returncode, 1, result.stderr)
            doc = json.loads(result.stdout)
            self.assertEqual(doc["schema"], schema)
            self.assertFalse(doc["canonical"])
            self.assertEqual(self.file.read_bytes(), source)
            if flag == "--edits":
                edits = doc["changes"][0]["edits"]
                rebuilt = source
                for start, end, replacement in reversed(edits):
                    rebuilt = rebuilt[:start] + replacement.encode() + rebuilt[end:]
        result = self.cli("--compact", self.file)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.file.read_bytes(), rebuilt)
        for flag in ("--json", "--edits"):
            result = self.cli("--compact", self.file, "--check", flag)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertTrue(json.loads(result.stdout)["canonical"])

    def test_refusals_do_not_write(self):
        for source in (
            b'module probe;\n@id("broken") fn main(\n',
            b"module probe;\n" + b" " * (1 << 20),
        ):
            for tail in (
                (),
                ("--check",),
                ("--check", "--json"),
                ("--check", "--edits"),
            ):
                with self.subTest(length=len(source), tail=tail):
                    self.file.write_bytes(source)
                    result = self.cli("--compact", self.file, *tail)
                    self.assertNotEqual(result.returncode, 0)
                    self.assertEqual(self.file.read_bytes(), source)


if __name__ == "__main__":
    unittest.main()
