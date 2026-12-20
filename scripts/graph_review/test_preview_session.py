"""Session isolation and cold-replay equivalence tests."""

import importlib.util
import io
import json
import subprocess
import sys
import contextlib
import os
from pathlib import Path
import runpy
import tempfile
import unittest
from unittest import mock

import edit_packet
import preview_edit
import preview_session

HERE = Path(__file__).resolve().parent
VERA = HERE.parents[1] / "benchmarks/cross-language-v1/vera"


class SessionUnit(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name).resolve()
        self.source = self.root / "source.spx"
        self.source.write_bytes(b"abc")
        self.compiler = self.root / "compiler"
        self.compiler.write_bytes(b"compiler")
        self.ids = mock.patch.object(
            preview_edit, "tools", return_value={"id": "stable"}
        )
        self.ids.start()
        self.addCleanup(self.ids.stop)

    def session(self, status="proved", limit=2):
        snap = mock.patch.object(
            preview_edit, "snapshot", return_value=({"status": status}, {}, None)
        )
        self.snapshot = snap.start()
        self.addCleanup(snap.stop)
        return preview_session.Session(
            self.compiler, self.source, "calls", self.root, limit
        )

    def test_proved_cache_and_exhaustion(self):
        s = self.session()
        self.assertIsNotNone(s.cached)
        with (
            mock.patch.object(
                preview_session.proof_delta,
                "compare",
                return_value={"counts": {"lost": 0, "removed": 0}},
            ),
            mock.patch.object(preview_edit, "render", return_value=b"report"),
        ):
            packet = edit_packet.pack(b"abc", b"abcd")
            s.preview(packet, 1)
            self.assertEqual(self.snapshot.call_count, 2)
            with self.assertRaises(ValueError):
                s.preview(packet, 1)
            s.preview(packet, 2)
            with self.assertRaises(ValueError):
                s.preview(packet, 3)

    def test_stream_refuses_truncation_duplicate_keys_noncanonical_and_limit(self):
        for wire in (b"[]", b'{"a":1,"a":2}\n', b"[ ]\n", b"x" * 33 + b"\n"):
            with (
                self.subTest(wire=wire),
                mock.patch.object(
                    sys,
                    "argv",
                    [
                        "preview_session",
                        "--scratch",
                        str(self.root),
                        "--profile",
                        "body",
                        "--before",
                        str(self.source),
                        "--compiler",
                        str(self.compiler),
                    ],
                ),
                mock.patch.object(sys, "stdin", mock.Mock(buffer=io.BytesIO(wire))),
                mock.patch.object(preview_session, "WIRE_LIMIT", 32),
                mock.patch.object(preview_session, "Session") as session,
                contextlib.redirect_stderr(io.StringIO()),
            ):
                self.assertEqual(preview_session.main(), 2)
                session.return_value.preview.assert_not_called()

    def test_invalid_versions_baseline_and_budget(self):
        s = self.session(limit=5)
        for version in (-1, True, 1 << 53):
            with self.assertRaises(ValueError):
                s.preview(edit_packet.pack(b"abc", b"x"), version)
        with self.assertRaises(ValueError):
            s.preview(edit_packet.pack(b"other", b"abc"), 1)
        with self.assertRaises(ValueError):
            s.preview(edit_packet.pack(b"abc", b"x"), 1, max_bytes=0)
        self.assertEqual(self.snapshot.call_count, 1)

    def test_incomplete_and_refuted_not_cached(self):
        for status in ("incomplete", "refuted"):
            with self.subTest(status=status):
                s = self.session(status)
                self.assertIsNone(s.cached)

    def test_replay_is_cold(self):
        s = self.session()
        report = {"status": "review"}
        with (
            mock.patch.object(preview_edit, "generate", return_value=report) as cold,
            mock.patch.object(preview_edit, "render", return_value=b"report"),
        ):
            s.preview(edit_packet.pack(b"abc", b"ab"), 1, prior=b"receipt")
            cold.assert_called_once()
            self.assertEqual(self.snapshot.call_count, 1)

    def test_tool_and_compiler_drift_refused(self):
        s = self.session()
        self.compiler.write_bytes(b"new compiler")
        with self.assertRaises(ValueError):
            s.preview(edit_packet.pack(b"abc", b"x"), 1)

    def test_drift_refused(self):
        s = self.session()
        self.source.write_bytes(b"changed")
        with self.assertRaises(ValueError):
            s.preview(edit_packet.pack(b"abc", b"x"), 1)


@unittest.skipUnless(
    os.environ.get("SPX") and importlib.util.find_spec("z3"),
    "set SPX and install z3-solver",
)
class LiveSession(unittest.TestCase):
    def test_live_stream_keeps_original_baseline_then_rejects_stale_version(self):
        fixtures = runpy.run_path(str(VERA / "measure.py"))["fixtures"]("semaprax")
        baseline = fixtures["identity"]
        encode = preview_session.review.encode

        def request(version, key):
            packet = json.loads(edit_packet.pack(baseline, fixtures[key]))
            return encode(["spx.preview-session.v1", version, packet, True, 4096, None])

        with tempfile.TemporaryDirectory() as name:
            root = Path(name).resolve()
            source = root / "saved.spx"
            source.write_bytes(baseline)
            reply = subprocess.run(
                [
                    sys.executable,
                    "-I",
                    "-B",
                    preview_session.__file__,
                    "--scratch",
                    root,
                    "--profile",
                    "body",
                    "--before",
                    source,
                    "--compiler",
                    os.environ["SPX"],
                ],
                input=request(1, "wrong_body")
                + request(2, "identity")
                + request(2, "identity"),
                capture_output=True,
                timeout=90,
            )
            self.assertEqual(reply.returncode, 2)
            self.assertIn(b"stale version", reply.stderr)
            rows = [json.loads(line) for line in reply.stdout.splitlines()]
            self.assertEqual(
                [(v, code, r["status"]) for _, v, code, r in rows],
                [(1, 3, "refuted"), (2, 0, "clear")],
            )
            self.assertEqual(list(root.iterdir()), [source])
            self.assertEqual(source.read_bytes(), baseline)

    def test_all_profiles_equal_cold_and_replay(self):
        fixtures = runpy.run_path(str(VERA / "measure.py"))["fixtures"]("semaprax")
        cases = [("body", fixtures["identity"], fixtures["wrong_body"])]
        for profile, folder, good, bad in [
            ("calls", "calls", "generic_good", "generic_bad"),
            ("templates", "calls", "generic_good", "generic_bad"),
            ("induction", "recursion", "good", "bad_base"),
        ]:
            cases.append(
                (
                    profile,
                    *(
                        (VERA / folder / (name + ".spx")).read_bytes()
                        for name in (good, bad)
                    ),
                )
            )
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            before, after = root / "before.spx", root / "after.spx"
            compiler = Path(os.environ["SPX"])
            saved = tempfile.tempdir
            try:
                tempfile.tempdir = str(root)
                for profile, a, b in cases:
                    with self.subTest(profile=profile):
                        before.write_bytes(a)
                        after.write_bytes(b)
                        cold = preview_edit.generate(compiler, before, after, profile)
                        full = preview_edit.render(
                            cold, False, preview_edit.review.MAX_REPORT, None
                        )
                        session = preview_session.Session(
                            compiler, before, profile, root
                        )
                        packet = edit_packet.pack(a, b)
                        self.assertEqual(session.preview(packet, 1)[1], full)
                        self.assertEqual(
                            session.preview(packet, 2, prior=full)[1], full
                        )
                        compact = preview_edit.render(
                            cold, True, preview_edit.review.MAX_REPORT, None
                        )
                        self.assertEqual(
                            session.preview(packet, 3, compact=True)[1], compact
                        )
                        with self.assertRaises(ValueError):
                            session.preview(packet, 4, prior=b"{}\n")
            finally:
                tempfile.tempdir = saved
