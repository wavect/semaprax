"""Transactional body batches, including comparison with the cold oracle."""

import importlib.util
import os
from pathlib import Path
import runpy
import tempfile
import unittest
from unittest.mock import patch

import body_replay
import edit_packet
import preview_edit
import preview_session
import prove_body
import review

SPX = os.environ.get("SPX")
Z3 = importlib.util.find_spec("z3") is not None
VERA = Path(__file__).resolve().parents[2] / "benchmarks/cross-language-v1/vera"


class BatchControls(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        source = self.root / "source.spx"
        source.write_bytes(b"abc")
        compiler = self.root / "compiler"
        compiler.write_bytes(b"compiler")
        for stub in (
            patch.object(preview_edit, "tools", return_value={"id": "stable"}),
            patch.object(
                preview_session.Session,
                "_snapshot",
                return_value=({"status": "proved"}, {}, None),
            ),
            patch.object(preview_edit, "compare", return_value={"status": "clear"}),
        ):
            stub.start()
            self.addCleanup(stub.stop)
        self.session = preview_session.Session(
            compiler, source, "body", self.root, incremental=True
        )
        self.packet = edit_packet.pack(b"abc", b"xyz")
        self.request = self.packet, 0

    def test_strict_packets_versions_and_bounds(self):
        s = self.session
        for edits in (
            None,
            [],
            [self.request] * 17,
            [1],
            [(self.packet,)],
            [self.request, self.request],
            [(b"?", 1)],
            [(bytearray(self.packet), 0)],
            [(self.packet, False)],
            [(self.packet, -1)],
            [(self.packet, 1 << 53)],
            [(self.packet, 2), (self.packet, 1)],
            [(edit_packet.pack(b"stale", b"xyz"), 0)],
            [(self.packet + b" ", 0)],
        ):
            with self.assertRaises(ValueError):
                s.preview_batch(edits)
        for options in (
            {"compact": 1},
            {"max_bytes": True},
            {"max_bytes": 0},
            {"max_bytes": review.MAX_REPORT + 1},
        ):
            with self.assertRaises(ValueError):
                s.preview_batch([self.request], **options)
        with patch.object(preview_session, "BATCH_INPUT_LIMIT", 2):
            with self.assertRaisesRegex(ValueError, "packet budget"):
                s.preview_batch([self.request])
        # A tiny packet can expand to almost the entire baseline.
        s.source = b"x" * 256
        with patch.object(preview_session, "BATCH_INPUT_LIMIT", 255):
            with self.assertRaisesRegex(ValueError, "source budget"):
                s.preview_batch([(edit_packet.pack(s.source, s.source), 0)])
        self.assertEqual(s.version, -1)

    def test_proved_incremental_body_only(self):
        s = self.session
        for field, value in (("_cache", None), ("_cached", None), ("profile", "calls")):
            with (
                patch.object(s, field, value),
                self.assertRaisesRegex(ValueError, "proved incremental"),
            ):
                s.preview_batch([self.request])

    def test_response_limit_includes_duplicate_bytes_and_failed_attempts(self):
        s = self.session
        size = len(review.encode({"status": "clear"}))
        edits = [self.request, (self.packet, 1)]
        with self.assertRaisesRegex(ValueError, "response limit"):
            s.preview_batch(edits, max_bytes=2 * size - 1)
        self.assertEqual((s.version, s.requests), (-1, 2))
        rows = s.preview_batch(edits, max_bytes=2 * size)
        self.assertEqual([len(wire) for _, wire in rows], [size, size])
        self.assertEqual((s.version, s.requests), (1, 4))
        with self.assertRaisesRegex(ValueError, "stale version"):
            s.preview_batch([self.request])
        s.limit = s.requests + 1
        with self.assertRaisesRegex(ValueError, "session exhausted"):
            s.preview_batch([(self.packet, 2), (self.packet, 3)])

    def test_drift_at_end_discards_pending_results(self):
        s = self.session
        for file in (s.compiler, s.before):
            original = file.read_bytes()

            def drift(*a, **kw):
                file.write_bytes(original + b"!")
                return {"status": "clear"}

            with (
                patch.object(preview_edit, "compare", side_effect=drift),
                self.assertRaisesRegex(ValueError, "input or tool drift"),
            ):
                s.preview_batch([self.request])
            file.write_bytes(original)
        with (
            patch.object(preview_edit, "tools", side_effect=[s.ids, {}]),
            self.assertRaisesRegex(ValueError, "input or tool drift"),
        ):
            s.preview_batch([self.request])

        def tamper(path, *args):
            path.write_bytes(b"changed")
            return ({"status": "proved"}, {}, None)

        with (
            patch.object(s, "_snapshot", side_effect=tamper),
            self.assertRaisesRegex(ValueError, "candidate drift"),
        ):
            s.preview_batch([self.request])
        self.assertEqual(s.version, -1)


@unittest.skipUnless(SPX and Z3, "set SPX and install z3-solver")
class LiveBatch(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.addCleanup(setattr, tempfile, "tempdir", tempfile.tempdir)
        tempfile.tempdir = str(self.root)
        self.fixtures = runpy.run_path(str(VERA / "measure.py"))["fixtures"]("semaprax")
        self.old = self.fixtures["identity"]
        self.edit = self.old.replace(b"    x\n", b"    x + 0\n")
        self.before = self.root / "saved.spx"
        self.before.write_bytes(self.old)
        self.session = preview_session.Session(
            Path(SPX), self.before, "body", self.root, incremental=True
        )

    def packets(self, sources):
        return [
            (edit_packet.pack(self.old, v), i)
            for i, v in enumerate(sources, self.session.version + 1)
        ]

    def test_exact_cold_bytes_reuse_and_replay(self):
        s = self.session
        broken = self.fixtures["wrong_body"]
        incomplete = self.old.replace(b"    0\n", b"    score(0)\n")
        sources = [self.old, self.edit, broken, incomplete] * 2
        after = self.root / "candidate.spx"
        cold = {}
        for candidate in sources[:4]:
            after.write_bytes(candidate)
            cold[candidate] = preview_edit.generate(
                s.compiler, self.before, after, "body"
            )
        for compact in (False, True):
            with (
                patch.object(
                    prove_body, "tool_ids", wraps=prove_body.tool_ids
                ) as tools,
                patch.object(
                    review, "compile_snapshot", wraps=review.compile_snapshot
                ) as graphs,
                patch.object(body_replay, "replay", wraps=body_replay.replay) as replay,
            ):
                rows = s.preview_batch(self.packets(sources), compact=compact)
            # One changed clear candidate, two refutations (with replay), two incomplete.
            self.assertEqual(
                (tools.call_count, graphs.call_count, replay.call_count), (2, 7, 2)
            )
            expected = [
                (
                    preview_edit.EXIT[cold[v]["status"]],
                    preview_edit.render(cold[v], compact, review.MAX_REPORT, None),
                )
                for v in sources
            ]
            self.assertEqual(rows, expected)
        prior = review.encode(cold[self.edit])
        with patch.object(
            review, "compile_snapshot", wraps=review.compile_snapshot
        ) as graphs:
            self.assertEqual(
                s.preview(*self.packets([self.edit])[0], prior=prior), (0, prior)
            )
            self.assertEqual(graphs.call_count, 4)
        self.assertEqual(self.before.read_bytes(), self.old)

    def test_late_failure_preserves_caches_and_version(self):
        s = self.session
        stats = dict(s.stats)
        baseline = s.cached
        with self.assertRaisesRegex(ValueError, "graph refused"):
            s.preview_batch(self.packets([self.edit, b"invalid"]))
        self.assertEqual((s.version, dict(s.stats), s.cached), (-1, stats, baseline))
        results = s.preview_batch(self.packets([self.edit, self.old]))
        self.assertEqual([code for code, _ in results], [0, 0])
        self.assertEqual(s.stats["proofs"], stats["proofs"] + 1)
        self.assertEqual((s.version, s.requests, s.cached), (1, 4, baseline))
