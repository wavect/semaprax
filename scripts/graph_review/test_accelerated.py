"""Full-byte identity, isolation and replay in warm batch scopes."""

from contextvars import Context
import hashlib
import io
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import body_replay
import edit_packet
import preview_edit
import preview_session as ps
import regression
import review
from test_prove_live import SPX, Z3, source


class ByteIdentity(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.compiler = self.root / "compiler"
        self.compiler.write_bytes(b"0123456789")
        self.base = self.root / "base.spx"
        self.base.write_bytes(b"before")
        for stub in (
            patch.object(ps, "_MIN_PINNED", 8),
            patch.object(ps, "_CHUNK", 4),
            patch.object(ps.Session, "_session_tools", return_value=()),
            patch.object(preview_edit, "tools", return_value={}),
            patch.object(
                ps.Session, "_snapshot", return_value=({"status": "proved"}, {}, None)
            ),
            patch.object(preview_edit, "compare", return_value={"status": "clear"}),
        ):
            stub.start()
            self.addCleanup(stub.stop)
        self.session = self.create()
        self.packet = edit_packet.pack(b"before", b"before")

    def create(self):
        return ps.Session(self.compiler, self.base, "body", self.root, incremental=True)

    def test_scoped_exact_reads_and_consecutive_calls(self):
        session = self.session
        other = self.create()
        with session.accelerated() as metrics:
            self.assertTrue(metrics.active)
            self.assertEqual(metrics.stats()["bytes"], 10)
            with self.assertRaisesRegex(ValueError, "nested"):
                with other.accelerated():
                    self.fail("unexpected nested acceleration")
            expected = other.preview_batch([(self.packet, 0)])
            self.assertEqual(metrics.stats()["hits"], 0)
            # Tool reads outside the actual batch retain cold SHA-256.
            self.assertEqual(regression.file_digest(self.compiler), session.binary)
            self.assertEqual(metrics.stats()["hits"], 0)
            self.assertEqual(session.preview_batch([(self.packet, 0)]), expected)
            self.assertEqual(metrics.stats()["hits"], 2)
            self.assertEqual(metrics.stats()["compared_bytes"], 20)
            # A separate logical context sees no acceleration.
            Context().run(session.preview_batch, [(self.packet, 1)])
            self.assertEqual(metrics.stats()["hits"], 2)
        self.assertFalse(metrics.active)
        self.assertIsNone(review._tool_reads.get())
        with session.accelerated() as fresh:
            self.assertEqual(fresh.stats()["hits"], 0)
            self.assertEqual(session.preview_batch([(self.packet, 2)]), expected)
        self.assertFalse(fresh.active)

    def test_mutation_and_shorter_or_longer_replacement(self):
        session = self.session
        original = self.compiler.read_bytes()
        for data in (b"012345678x", original[:-1], original + b"x"):
            self.compiler.write_bytes(original)
            saved = self.compiler.stat()
            with session.accelerated() as metrics:
                replacement = self.root / "changed"
                replacement.write_bytes(data)
                os.utime(replacement, ns=(saved.st_atime_ns, saved.st_mtime_ns))
                replacement.replace(self.compiler)
                with self.assertRaisesRegex(ValueError, "tool (byte|length) drift"):
                    session.preview_batch([(self.packet, 0)])
                self.assertFalse(metrics.active)
                self.assertEqual(session.version, -1)
                self.assertIsNone(review._tool_reads.get())

    def test_pin_must_match_prior_session_and_late_drift_discards_results(self):
        session = self.session
        original = self.compiler.read_bytes()
        self.compiler.write_bytes(original[::-1])
        with self.assertRaisesRegex(ValueError, "input or tool drift"):
            with session.accelerated():
                self.fail("changed baseline pins")
        self.compiler.write_bytes(original)
        before = dict(session.stats)

        def drift(*a, **kw):
            self.compiler.write_bytes(original[::-1])
            return {"status": "clear"}

        with (
            session.accelerated() as metrics,
            patch.object(preview_edit, "compare", side_effect=drift),
            self.assertRaisesRegex(ValueError, "tool byte drift"),
        ):
            session.preview_batch([(self.packet, 0)])
        self.assertFalse(metrics.active)
        self.assertEqual((session.version, dict(session.stats)), (-1, before))

    def test_reused_block_cannot_mask_truncation_or_inner_drift(self):
        for changed in (b"abcda", b"abcdabXdxy"):
            self.compiler.write_bytes(b"abcdabcdxy")
            pins = ps._ToolReads()
            with pins.checking():
                digest = regression.file_digest(self.compiler)
                pins.freeze()
                self.assertEqual(regression.file_digest(self.compiler), digest)
                self.assertEqual(pins._buffer, b"abcd")
            self.compiler.write_bytes(changed)
            with self.assertRaisesRegex(ValueError, "tool byte drift"), pins.checking():
                regression.file_digest(self.compiler)
            self.assertFalse(pins._buffer)
            self.assertFalse(pins.metrics.active)

    def test_short_reads_and_exact_aggregate_limit(self):
        second = self.root / "second"
        second.write_bytes(b"abcdefgh")
        with patch.object(ps, "_MAX_PINNED", 10):
            pins = ps._ToolReads()
        with pins.checking():
            digest = regression.file_digest(self.compiler)
            self.assertEqual(digest, review.digest(self.compiler.read_bytes()))
            self.assertEqual(
                regression.file_digest(second), review.digest(second.read_bytes())
            )
        pins.freeze()
        self.assertEqual(pins.metrics.stats()["files"], 1)
        with pins.checking():
            second.write_bytes(b"ABCD1234")
            self.assertEqual(
                regression.file_digest(second), review.digest(second.read_bytes())
            )
        self.assertEqual(pins.metrics.stats()["fallbacks"], 1)

        class Short(io.BytesIO):
            def read(self, n):
                return super().read(min(n, 2))

        with self.assertRaisesRegex(ValueError, "tool byte drift"), pins.checking():
            pins.digest(self.compiler, Short(self.compiler.read_bytes()))
        self.assertFalse(pins.metrics.active)
        self.assertFalse(pins._entries)

    def test_rejected_packet_tears_down_fast_path(self):
        with self.session.accelerated() as saved:
            with self.assertRaises(ValueError):
                self.session.preview_batch([])
            self.assertFalse(saved.active)
            self.assertIsNone(review._tool_reads.get())
            with self.assertRaisesRegex(ValueError, "closed tool read scope"):
                self.session.preview_batch([(self.packet, 0)])
        self.assertEqual(self.session.version, -1)


@unittest.skipUnless(SPX and Z3, "requires SPX and the body solver")
class LivePreview(unittest.TestCase):
    def test_fresh_trace_and_independent_cold_read(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            compiler = Path(SPX).resolve()
            before = root / "base.spx"
            after = root / "candidate.spx"
            before.write_text(source())
            after.write_text(source(body="1"))
            edit = edit_packet.pack(before.read_bytes(), after.read_bytes())
            expected = preview_edit.generate(compiler, before, after, "body")
            raw = review.encode(expected)
            self.assertEqual(expected["status"], "refuted")
            session = ps.Session(compiler, before, "body", root, incremental=True)
            with (
                session.accelerated() as saved,
                patch.object(body_replay, "replay", wraps=body_replay.replay) as replay,
            ):
                replies = session.preview_batch([(edit, 0), (edit, 1)])
                self.assertEqual(replies, [(3, raw), (3, raw)])
                self.assertEqual(replay.call_count, 2)
                counts = saved.stats()
                self.assertGreater(counts["hits"], 0)
                with patch.object(
                    hashlib, "file_digest", wraps=hashlib.file_digest
                ) as hashed:
                    session.preview(edit, 2, prior=raw)
                self.assertTrue(
                    any(
                        Path(c.args[0].name).resolve() == compiler
                        for c in hashed.call_args_list
                    )
                )
                self.assertEqual(saved.stats(), counts)
                self.assertEqual(replay.call_count, 3)
