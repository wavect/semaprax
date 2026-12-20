"""Live census and closed suggestion refusal controls."""

import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
import repair_check as rc
import repair_census as census

SPX = os.environ.get("SPX")


@unittest.skipUnless(SPX, "set SPX to a trusted absolute compiler")
class CensusLive(unittest.TestCase):
    def test_census_and_stale(self):
        with tempfile.TemporaryDirectory() as d:
            receipt = Path(d) / "receipt.json"
            cmd = [
                sys.executable,
                "-I",
                "-B",
                str(Path(census.__file__)),
                "--compiler",
                SPX,
            ]
            result = subprocess.run(cmd, capture_output=True, timeout=180)
            self.assertEqual(result.returncode, 0, result.stderr)
            receipt.write_bytes(result.stdout)
            replay = subprocess.run(
                cmd + ["--verify", str(receipt)], capture_output=True, timeout=180
            )
            self.assertEqual(replay.stdout, result.stdout)
            receipt.write_bytes(result.stdout + b" ")
            stale = subprocess.run(
                cmd + ["--verify", str(receipt)], capture_output=True, timeout=180
            )
            self.assertNotEqual(stale.returncode, 0)
            self.assertEqual(stale.stdout, b"")

    def test_lookalike_later_error_and_limits(self):
        for body in (
            "let x: u8 = 256; 0",
            'let x = "a"; let y = x + "b"; 0',
            "let y: i32 = 2; false",
        ):
            source = (census.PREFIX + "{ " + body + " }\n").encode()
            p = rc.invoke(Path(SPX), source, "suggest", "65536")
            self.assertEqual(p["outcome"], "unsupported")
            self.assertEqual(p["edits"], [])
        source = (
            "module demo;\n"
            + "# comment\n" * 129
            + '@id("app.main") fn main() -> i64 { 0 }\n'
        ).encode()
        p = rc.invoke(Path(SPX), source, "suggest", "65536")
        self.assertEqual(p["outcome"], "limit")
        self.assertEqual(p["edits"], [])
        case = census.CASES["SPX-P001"][0].encode()
        bad = subprocess.run(
            [
                SPX,
                "editor-buffer",
                "preview",
                "sha256:" + "0" * 64,
                "sha256:" + "0" * 64,
            ],
            input=case,
            capture_output=True,
            timeout=60,
        )
        self.assertNotEqual(bad.returncode, 0)
        self.assertEqual(bad.stdout, b"")

    def test_multiple_utf8_byte_edits(self):
        source = 'module demo;\n// π 📚\n# first\n// é\n# second\n@id("app.main") fn main() -> i64 { 0 }\n'.encode()
        target = source.replace(b"#", b"//")
        offsets = [source.index(b"#"), source.rindex(b"#")]
        compiler = Path(SPX)
        edits = rc.invoke(compiler, source, "suggest", "65536")["edits"]
        self.assertEqual(edits, [[i, i + 1, "//", "SPX-P001"] for i in offsets])
        rebuilt = source
        for start, end, text, _ in reversed(edits):
            rebuilt = rebuilt[:start] + text.encode() + rebuilt[end:]
        self.assertEqual(rebuilt, target)
        preview = rc.invoke(
            compiler,
            source,
            "preview",
            rc.review.digest(source),
            rc.review.digest(target),
        )
        self.assertEqual(preview["source"].encode(), target)
        self.assertEqual(rc.check(compiler, target)["status"], "valid")
