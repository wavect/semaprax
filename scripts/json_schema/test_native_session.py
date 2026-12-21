"""Focused integration with caller-selected tools in private scratch."""

import base64
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from admission import Refusal
import diagnostic_batch
import native_session
import native_wire
import validate_batch
import validate_document

SCHEMA = b'{"type":"array","items":{"type":"integer"}}'
DOCS = [b"[1]", b'{"not-a-source-literal":0}', b"[false,null]", b"\x00", b""]
TOOLS = ("SPX", "EMITTER", "CLANG")


def request(schemas, rows):
    def b64(data):
        return base64.b64encode(data).decode("ascii")

    return (
        json.dumps(
            dict(
                schemas=list(map(b64, schemas)),
                documents=[dict(schema=i, document=b64(doc)) for i, doc in rows],
            )
        ).encode()
        + b"\n"
    )


@unittest.skipUnless(
    all(os.getenv(name) for name in TOOLS), "set SPX, EMITTER and CLANG"
)
class Dynamic(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.compiler, self.emitter, self.cc = (
            Path(os.environ[name]) for name in TOOLS
        )

    def test_interpreter_parity_and_drift(self):
        work = self.root / "build"
        work.mkdir()
        session = native_session.prepare(
            SCHEMA, self.compiler, self.emitter, self.cc, work
        )
        entry = work / "app/src/app.spx"
        self.assertEqual(entry.read_bytes(), native_session.ENTRY)
        docs = DOCS + [b"[1]", b"1" + b" " * 4095]
        results = session.run(docs)
        inputs = [(session.report, session.binding, d) for d in docs]
        packet = diagnostic_batch.mixed_packet(inputs, results)
        reports = diagnostic_batch.expand_mixed(packet, inputs).splitlines(
            keepends=True
        )
        for doc, report in zip(DOCS, reports, strict=False):
            expected, _ = validate_document.validate(
                SCHEMA, doc, self.compiler, self.root
            )
            self.assertEqual(report, expected)
        self.assertEqual(reports[0], reports[-2])
        self.assertEqual(json.loads(reports[-1])["errors"][0]["keyword"], "type")
        self.assertEqual(entry.read_bytes(), native_session.ENTRY)
        good = native_wire.request(DOCS)
        for bad in (good[:-1], good + b"x", b"", good[:6] + b"\xff" * 4):
            run = subprocess.run(
                [work / "native"], input=bad, capture_output=True, timeout=5
            )
            self.assertNotEqual(run.returncode, 0)
            self.assertEqual(run.stdout, b"")
        for name in (
            "app/src/equality.spx",
            "app/src/validator.spx",
            "app/semaprax.toml",
            "native_driver.c",
            "entry.c",
            "native",
        ):
            path = work / name
            original = path.read_bytes()
            path.write_bytes(original + b" ")
            with self.assertRaisesRegex(Refusal, "dependency-drift"):
                session.run(DOCS)
            path.write_bytes(original)
        session.report["errors"].pop()
        with self.assertRaisesRegex(Refusal, "stale"):
            session.run(DOCS)

    def test_native_boundaries(self):
        session = native_session.prepare(
            SCHEMA, self.compiler, self.emitter, self.cc, self.root
        )
        docs = [b"[" + b",".join([b"null"] * count) + b"]" for count in (64, 65)]
        docs.append(b"[]")
        words = session.run(docs)
        self.assertEqual(list(map(len, words)), [65, 65, 1])
        self.assertEqual(words[0][-1], 0)
        self.assertGreater(words[1][-1], 0)
        self.assertEqual(words[2], [0])
        inputs = [(session.report, session.binding, d) for d in docs]
        packet = diagnostic_batch.mixed_packet(inputs, words)
        results = list(
            map(json.loads, diagnostic_batch.expand_mixed(packet, inputs).splitlines())
        )
        self.assertEqual([r["truncated"] for r in results], [False, True, False])
        for result in results[:2]:
            self.assertEqual(
                [(e["instancePath"], e["offset"]) for e in result["errors"]],
                [(f"/{i}", 1 + 5 * i) for i in range(64)],
            )
        self.assertEqual(session.run([b"[]" + b" " * 4094] * 32), [[0]] * 32)

    def test_false_success_cannot_become_ready(self):
        import io

        out = io.BytesIO()
        with (
            patch.object(native_session.Session, "run", return_value=[[0]]),
            self.assertRaisesRegex(Refusal, "native-control"),
        ):
            validate_batch.run_prepared(
                io.BytesIO(b'{"schemas":["e30="]}\n'),
                out,
                self.compiler,
                self.emitter,
                self.cc,
                self.root,
            )
        self.assertEqual(out.getvalue(), b"")
        self.assertEqual(list(self.root.iterdir()), [])

    def cli(self, raw, *options, cc=None):
        output = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                validate_batch.__file__,
                "--compiler",
                self.compiler,
                "--emitter",
                self.emitter,
                "--cc",
                cc or self.cc,
                "--scratch",
                self.root,
                *options,
            ],
            input=raw,
            capture_output=True,
            timeout=160,
        )
        self.assertEqual(list(self.root.iterdir()), [])
        return output

    def test_mixed_cli(self):
        raw = request(
            [SCHEMA, b'{"type":"null"}', SCHEMA],
            [(0, DOCS[0]), (1, b"0"), (2, DOCS[2]), (1, b"\x00")],
        )
        run = self.cli(raw)
        self.assertEqual((run.returncode, run.stderr), (0, b""))
        self.assertEqual(
            [
                [e["keyword"] for e in json.loads(row)["errors"]]
                for row in run.stdout.splitlines()
            ],
            [[], ["type"], ["type", "type"], ["document"]],
        )
        error = self.cli(raw, cc=Path("/usr/bin/false"))
        self.assertEqual((error.returncode, error.stdout), (2, b""))
        self.assertEqual(json.loads(error.stderr)["error"], "native-execution")

    def test_session_fails_closed_at_first_bad_frame(self):
        valid = request([SCHEMA], [(0, DOCS[0])])
        run = self.cli(valid + valid + b"{}\n" + valid, "--session", "--packet")
        self.assertEqual(run.returncode, 2)
        first, second = run.stdout.splitlines()
        self.assertEqual(first, second)
        self.assertEqual(json.loads(first)[0], diagnostic_batch.MIXED)
        self.assertEqual(json.loads(run.stderr)["error"], "request")
