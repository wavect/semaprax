"""Independent expansion and live replay checks for the local client."""

import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import markers as m

SRC = b"# A\n# B\n# C\n"
DST = SRC.replace(b"#", b"//")
PLAN = dict(
    status="rejected",
    outcome="checked",
    candidate_warnings=0,
    candidate_sha256=m.r.digest(DST),
    count=3,
    runs=[[0, 4, 3]],
)


def wire(op, source, projection):
    return m.r.encode(
        dict(
            schema="semaprax.editor-buffer.v1",
            operation=op,
            source_sha256=m.r.digest(source),
            projection=projection,
        )
    )


class Decoder(unittest.TestCase):
    def test_runs(self):
        self.assertEqual(m.expand(SRC, PLAN), DST)
        for changes in (
            dict(runs=[[0, 4, 2], [8, 0, 1]]),
            dict(runs=[[0, 4, 2], [4, 0, 1]]),
            dict(runs=[[0, 4, 2], [8, 1, 1]]),
            dict(runs=[[0, 3, 3]]),
            dict(runs=[[False, 4, 3]]),
            dict(runs=[[0, 4, 4]]),
            dict(runs=[[0, 0, 3]]),
            dict(runs=[[0, -1, 3]]),
            dict(count=True),
            dict(count=m.MAX_EDITS + 1),
            dict(candidate_warnings=False),
            dict(candidate_sha256=m.r.digest(SRC)),
            dict(extra=True),
        ):
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                m.expand(SRC, PLAN | changes)

    def test_prose(self):
        for buf in (b"a# x", b"# ", b"# x;", b"#x", b'# "x"', b"# @id", b"  # a = b"):
            with self.subTest(buf=buf), self.assertRaises(ValueError):
                m.expand(
                    buf,
                    PLAN
                    | dict(
                        count=1,
                        runs=[[buf.index(b"#"), 0, 1]],
                        candidate_sha256=m.r.digest(buf.replace(b"#", b"//")),
                    ),
                )

    def test_envelope(self):
        raw = wire("suggest-markers", SRC, PLAN)
        for bad in (
            raw + raw,
            raw.rstrip(),
            raw.replace(b'"count":3', b'"count":3,"count":3'),
            raw.replace(b'"count":3', b'"count":NaN'),
            wire("suggest-markers", DST, PLAN),
            wire("preview-markers", SRC, PLAN),
        ):
            with self.assertRaises(ValueError):
                m.envelope(bad, SRC, "suggest-markers")

    def test_preview_and_diagnostics_are_independent(self):
        plan = wire("suggest-markers", SRC, PLAN)
        good = dict(
            status="valid",
            source=DST.decode(),
            candidate_sha256=m.r.digest(DST),
            warnings=0,
        )
        checked = dict(status="valid", diagnostics=[])
        for view, check in (
            (good | dict(source="changed"), checked),
            (good | dict(warnings=True), checked),
            (good, dict(status="rejected", diagnostics=[])),
            (good, checked | dict(diagnostics=[dict(severity="error")])),
        ):
            responses = [
                (0, plan),
                (0, wire("preview-markers", SRC, view)),
                (0, wire("check", DST, check)),
            ]
            with (
                patch.object(m.r, "invoke", side_effect=responses),
                self.assertRaises(ValueError),
            ):
                m.verify(Path(sys.executable).resolve(), Path.cwd(), SRC)


@unittest.skipUnless(os.environ.get("SPX"), "set SPX to a built compiler")
class Live(unittest.TestCase):
    def call(self, source, *args):
        with tempfile.TemporaryDirectory() as root:
            proc = subprocess.run(
                [
                    sys.executable,
                    "-I",
                    "-B",
                    m.__file__,
                    "--scratch",
                    root,
                    "--compiler",
                    os.environ["SPX"],
                    *args,
                ],
                input=source,
                capture_output=True,
                timeout=30,
            )
            self.assertEqual(list(Path(root).iterdir()), [])
            return proc

    def test_utf8(self):
        buf = 'module demo;\r\n\t# café\r\n# 树\r\n@id("app.main") fn main() -> i64 { 42 }\r\n'.encode()
        for flags, expected in (
            ((), b'{"checked":2,"warnings":0}\n'),
            (("--text",), buf.replace(b"#", b"//")),
        ):
            p = self.call(buf, *flags)
            self.assertEqual((p.returncode, p.stdout, p.stderr), (0, expected, b""))

    def test_checked_warnings(self):
        buf = b'module demo;\n# prose\nfn helper() -> i64 { 7 }\n@id("app.main") fn main() -> i64 { 0 }\n'
        p = self.call(buf)
        self.assertEqual((p.returncode, p.stderr), (0, b""))
        self.assertRegex(p.stdout, rb'^\{"checked":1,"warnings":[1-9][0-9]*\}\n$')

    def test_no_prefix(self):
        for buf in (
            b"x" * (m.r.MAX_SOURCE + 1),
            b"\xff",
            b"module demo;\n" + b"# A\n" * 53000,
            b'module demo;\n# A\n@id("app.main") fn main() -> i64 { decodeI32LE() }\n',
        ):
            p = self.call(buf, "--text")
            self.assertEqual(
                (p.returncode, p.stdout, p.stderr),
                (1, b"", b"checked marker preview unavailable\n"),
            )
