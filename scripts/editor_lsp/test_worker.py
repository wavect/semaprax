"""Synthetic transport tests and opt-in real compiler session test."""

import json
import hashlib
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import worker
from worker import Worker, _diagnostics

FAKE = """#!/usr/bin/python3
import hashlib, json, sys
from pathlib import Path
p = Path('starts')
p.write_text(p.read_text() + 'x' if p.exists() else 'x')
status = 0
for line in sys.stdin.buffer:
    request = line[:-1]
    source = json.loads(request)[0]
    if source == 'hang':
        import time
        time.sleep(120)
    code = int(source == 'invalid')
    status = max(status, code)
    rows = [{'code':'SPX-X001','severity':'error','message':'bad','path':'probe.spx','location':{'line':1,'column':1,'start':0,'end':1},'help':None}] if code else []
    doc = {'schema':'semaprax.check-verdict.v1','request':'sha256:'+hashlib.sha256(request).hexdigest(),'items':[[code, *rows]]}
    if source == 'digest': doc['request'] = 'bad'
    if source == 'extra': print('{}', flush=True)
    print(json.dumps(doc), flush=True)
sys.exit(status)
"""


class WorkerTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.compiler = self.root / "fake"
        self.compiler.write_text(FAKE)
        self.compiler.chmod(0o755)

    def tearDown(self):
        self.temp.cleanup()

    def test_roundtrip_and_rotation(self):
        w = Worker(self.compiler, self.root)
        self.assertEqual(w.check(b"good"), [])
        self.assertEqual(w.check(b"invalid")[0]["code"], "SPX-X001")
        for _ in range(64):
            self.assertEqual(w.check(b"good"), [])
        w.close()
        self.assertEqual((self.root / "starts").read_text(), "xx")

    def test_bad_reply_reaps_and_closes(self):
        for source in (b"digest", b"extra", b"\xff", b"x" * (256 * 1024 + 1)):
            w = Worker(self.compiler, self.root)
            with self.assertRaises(ValueError):
                w.check(source)
            self.assertIsNone(w.proc)
            with self.assertRaises(ValueError):
                w.check(b"good")

    def test_strict_verdict_decoding_aborts_before_accounting(self):
        def verdict(wire, variant):
            request = wire[:-1]
            row = {
                "code": "SPX-X",
                "severity": "error",
                "message": "bad",
                "path": "probe.spx",
                "location": None,
                "help": None,
            }
            doc = {
                "schema": "semaprax.check-verdict.v1",
                "request": "sha256:" + hashlib.sha256(request).hexdigest(),
                "items": [[1, row]],
            }
            if variant == "surrogate":
                row["message"] = "\ud800"
            if variant == "depth":
                doc["extra"] = [[[[0]]]]
                for _ in range(50):
                    doc["extra"] = [doc["extra"]]
            text = json.dumps(doc)
            if variant == "duplicate":
                text = text.replace('"items":', '"items": [], "items":', 1)
            return text.encode("utf-16" if variant == "utf16" else "utf-8") + b"\n"

        for variant in ("surrogate", "utf16", "duplicate", "depth"):
            with self.subTest(variant=variant):
                w = Worker(self.compiler, self.root)
                with patch.object(
                    w, "_exchange", side_effect=lambda wire: verdict(wire, variant)
                ):
                    with self.assertRaises(ValueError):
                        w.check(b"good")
                self.assertTrue(w.closed)
                self.assertIsNone(w.proc)
                self.assertEqual(
                    (w.frames, w.items, w.sent, w.received, w.status),
                    (0, 0, 0, 0, 0),
                )

    def test_verdict_preserves_non_bmp_diagnostic(self):
        def verdict(wire):
            row = {
                "code": "SPX-X",
                "severity": "error",
                "message": "bad 😀",
                "path": "probe.spx",
                "location": None,
                "help": "fix 😀",
            }
            doc = {
                "schema": "semaprax.check-verdict.v1",
                "request": "sha256:" + hashlib.sha256(wire[:-1]).hexdigest(),
                "items": [[1, row]],
            }
            return json.dumps(doc, ensure_ascii=False).encode() + b"\n"

        w = Worker(self.compiler, self.root)
        try:
            with patch.object(w, "_exchange", side_effect=verdict):
                self.assertEqual(w.check(b"good")[0]["message"], "bad 😀")
            self.assertEqual((w.frames, w.items, w.status), (1, 1, 1))
        finally:
            w.abort()

    def test_empty_prewarm_and_wrong_aggregate_exit(self):
        w = Worker(self.compiler, self.root)
        w.start()
        w.close()
        self.assertIsNone(w.proc)
        self.compiler.write_text(FAKE.replace("sys.exit(status)", "sys.exit(1-status)"))
        w = Worker(self.compiler, self.root)
        self.assertEqual(w.check(b"good"), [])
        with self.assertRaises(ValueError):
            w.close()
        self.assertIsNone(w.proc)

    def test_input_and_output_rollover_before_next_frame(self):
        w = Worker(self.compiler, self.root)
        w.check(b"good")
        w.sent = worker.SESSION_INPUT - 1
        self.assertEqual(w.check(b"good"), [])
        w.received = worker.SESSION_OUTPUT - worker.REPLY_LIMIT + 1
        self.assertEqual(w.check(b"good"), [])
        w.close()
        self.assertEqual((self.root / "starts").read_text(), "xxx")

    def test_timeout_reaps(self):
        old = worker.TIMEOUT
        worker.TIMEOUT = 0.1
        try:
            w = Worker(self.compiler, self.root)
            with self.assertRaises(ValueError):
                w.check(b"hang")
            self.assertIsNone(w.proc)
        finally:
            worker.TIMEOUT = old

    def test_rejects_bad_metadata_and_byte_boundaries(self):
        source = "é".encode()
        request = json.dumps(["é"], ensure_ascii=False, separators=(",", ":")).encode()
        import hashlib

        row = {
            "code": "SPX-X",
            "severity": "error",
            "message": "",
            "path": "probe.spx",
            "location": {"line": 1, "column": 1, "start": 1, "end": 2},
            "help": None,
        }
        doc = {
            "schema": "semaprax.check-verdict.v1",
            "request": "sha256:" + hashlib.sha256(request).hexdigest(),
            "items": [[1, row]],
        }
        with self.assertRaises(ValueError):
            _diagnostics(json.dumps(doc).encode(), request, source)
        row["location"]["start"] = 0
        doc["items"][0][0] = 0
        with self.assertRaises(ValueError):
            _diagnostics(json.dumps(doc).encode(), request, source)

    @unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
    def test_interleaved_outlines_are_bound_and_share_worker(self):
        import outline

        w = Worker(Path(os.environ["SPX"]), self.root)
        valid = b'module sample; @id("main") fn main() -> i64 { 0 }'
        try:
            self.assertEqual(w.check(valid), [])
            proc = w.proc
            self.assertEqual(
                w.outline(valid), outline.load(w.compiler, self.root, valid)
            )
            self.assertIsNone(w.outline(b"module ?"))
            self.assertEqual(w.check(valid), [])
            self.assertIs(w.proc, proc)
            self.assertEqual(w.frames, 4)
            w.frames = 64
            self.assertEqual(w.outline(valid)[0]["id"], "main")
            self.assertIsNot(w.proc, proc)
            self.assertEqual(w.frames, 1)
        finally:
            w.close()

    def test_malformed_outline_aborts_worker(self):
        w = Worker(self.compiler, self.root)
        with self.assertRaises(ValueError):
            w.outline(b"bad")
        self.assertIsNone(w.proc)
        self.assertTrue(w.closed)

    @unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
    def test_real_compiler_66_checks(self):
        w = Worker(Path(os.environ["SPX"]), self.root)
        valid = b'module sample;\n@id("main") fn main() -> i64 { 0 }\n'
        invalid = b'module sample;\n@id("main") fn main() -> i64 { true }\n'
        for index in range(66):
            rows = w.check(invalid if index == 1 else valid)
            self.assertEqual(any(r["severity"] == "error" for r in rows), index == 1)
        w.close()


if __name__ == "__main__":
    unittest.main()
