"""Private editor lint transport, mixed session accounting and recovery."""

import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

from interactive.resident import ReviewWorker
from lint_support import lint_evidence
from projection import digest
from wire import compact
import worker

SOURCE = (
    '// ☀\r\nmodule advice;\r\n@id("app.main") fn main() -> i64 { 42; 0 }\r\n'.encode()
)
REQUEST = compact({"lintReview": SOURCE.decode()})
WARNING = dict(
    severity="warning",
    code="SPX-X",
    path="probe.spx",
    message="warning",
    location=None,
    help=None,
)


def receipt():
    start = SOURCE.index(b"42")
    return dict(
        schema="semaprax.editor-lint.v1",
        request=digest(REQUEST),
        items=[[0]],
        review=dict(
            schema="semaprax.lint-review.v1",
            authority="none",
            source=digest(SOURCE),
            revision=digest(b"graph"),
            functions=[dict(id="app.main", persistent=True, skipped=None)],
            complete=True,
            compiler_warnings=0,
            total=1,
            counts={"SPX-LINT001": 1},
            findings=[
                dict(
                    code="SPX-LINT001",
                    function="app.main",
                    subject=digest(b"42"),
                    start=start,
                    end=start + 2,
                    line=3,
                )
            ],
        ),
    )


class Transport(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR"))
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def fake(self, reply):
        w = ReviewWorker(Path(__file__).resolve(), self.root)

        def start():
            w.proc = object()
            w.items = w.frames = w.sent = w.received = w.status = 0

        def finish():
            w.proc = None

        for name, options in [
            ("start", dict(side_effect=start)),
            ("_finish", dict(side_effect=finish)),
            ("_exchange", dict(return_value=reply)),
        ]:
            self.enterContext(patch.object(w, name, **options))
        self.enterContext(patch.object(worker.launch, "reap"))
        return w

    def test_index_reuse_preserves_projection_and_rejects_stale_source(self):
        from projection import _publish_indexed, publish
        from positions import Index

        w = self.fake(compact(receipt()) + b"\n")
        (rows, _, extra), index = w._check_review_indexed(SOURCE)
        rows = rows + extra
        for encoding in ("utf-16", "utf-8"):
            with self.subTest(encoding=encoding):
                selected = (
                    index if index.encoding == encoding else Index(SOURCE, encoding)
                )
                self.assertEqual(
                    _publish_indexed("untitled:lint", 1, SOURCE, rows, selected),
                    publish("untitled:lint", 1, SOURCE, rows, encoding),
                )
        with self.assertRaises(ValueError):
            _publish_indexed("untitled:lint", 2, SOURCE + b" ", rows, index)
        malformed = [dict(rows[0], location=dict(start=4, end=5))]
        with self.assertRaises(ValueError):
            _publish_indexed("untitled:lint", 1, SOURCE, malformed, index)

    def test_request_counting_and_rotation(self):
        raw = compact(receipt()) + b"\n"
        for counter, limit in [
            ("items", 128),
            ("frames", 64),
            ("sent", worker.SESSION_INPUT - len(REQUEST)),
            ("received", worker.SESSION_OUTPUT - worker.REPLY_LIMIT + 1),
        ]:
            with self.subTest(counter=counter):
                w = self.fake(raw)
                ordinary, review, extra = w.check_review(SOURCE)
                w._exchange.assert_called_once_with(REQUEST + b"\n")
                self.assertEqual(ordinary, [])
                self.assertEqual(review, receipt()["review"])
                self.assertEqual([x["code"] for x in extra], ["SPX-LINT001"])
                setattr(w, counter, limit)
                w.check_review(SOURCE)
                w._finish.assert_called_once()
                self.assertEqual(
                    (w.items, w.frames, w.sent, w.received, w.status),
                    (1, 1, len(REQUEST) + 1, len(raw), 0),
                )

    def test_distinguishes_unavailable_lint_from_invalid_source(self):
        for status in (0, 1):
            row = dict(WARNING, severity="error" if status else "warning")
            raw = compact(dict(receipt(), items=[[status, row]], review=None)) + b"\n"
            w = self.fake(raw)
            ordinary, review, extra = w.check_review(SOURCE)
            self.assertEqual(ordinary, [row])
            self.assertIsNone(review)
            self.assertEqual(
                [r["code"] for r in extra], [] if status else ["SPX-LINT-UNAVAILABLE"]
            )
            self.assertEqual(w.status, status)

    def test_malformed_contracts_stop_the_worker_without_retry(self):
        expected = receipt()
        malformed = [
            dict(expected, schema="semaprax.check-verdict.v1"),
            dict(expected, other=True),
            dict(expected, request=digest(REQUEST + b"\n")),
            dict(expected, items=[[False]]),
            dict(expected, items=[[0], [0]]),
            dict(expected, items=[[1]]),
            dict(expected, items=[[0, WARNING]]),
            dict(expected, items=[[1, dict(WARNING, severity="error")]]),
            dict(expected, review={}),
            dict(expected, review=dict(expected["review"], source=digest(b"other"))),
            dict(expected, review=dict(expected["review"], compiler_warnings=True)),
            dict(expected, review=dict(expected["review"], counts={"SPX-LINT001": 2})),
        ]
        frames = [compact(doc) for doc in malformed]
        frames += [b'{"items":[],' + compact(expected)[1:], b"{", b"[]"]
        with patch.object(lint_evidence, "analyze") as fallback:
            for i, frame in enumerate(frames):
                with self.subTest(i=i):
                    w = self.fake(frame + b"\n")
                    with self.assertRaises(ValueError):
                        w.check_review(SOURCE)
                    self.assertTrue(w.closed)
                    self.assertIsNone(w.proc)
                    self.assertEqual(w.frames, 0)
                    with self.assertRaises(ValueError):
                        w.check_review(SOURCE)
                    w._exchange.assert_called_once()
            fallback.assert_not_called()

    def test_source_and_escaped_frame_limits_precede_spawn(self):
        for bad in (
            b"\xff",
            b"x" * (worker.SOURCE_LIMIT + 1),
            b"\x00" * worker.SOURCE_LIMIT,
        ):
            w = self.fake(b"")
            with self.assertRaises(ValueError):
                w.check_review(bad)
            w.start.assert_not_called()

    def test_stray_output_and_wrong_aggregate_exit_are_rejected(self):
        for ending in ("print('unsolicited output')", "sys.exit(1)"):
            program = "\n".join(
                (
                    "import sys",
                    "sys.stdin.buffer.readline()",
                    f"print({compact(receipt()).decode()!r},flush=True)",
                    "sys.stdin.buffer.read()",
                    ending,
                )
            )
            with self.subTest(ending=ending):
                w = ReviewWorker(sys.executable, self.root)
                self.addCleanup(w.abort)
                w.start(
                    worker.launch.spawn(
                        sys.executable,
                        self.root,
                        args=("-I", "-S", "-B", "-c", program),
                    )
                )
                self.assertEqual(w.check_review(SOURCE)[0], [])
                with self.assertRaises(ValueError):
                    w.close()
                self.assertTrue(w.closed)
                self.assertIsNone(w.proc)

    @unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
    def test_live_mixed_single_process_and_real_rotation(self):
        w = ReviewWorker(Path(os.environ["SPX"]).resolve(), self.root)
        self.addCleanup(w.abort)
        bad = b'module advice; @id("app.main") fn main() -> i64 { missing }'
        with (
            patch.object(
                lint_evidence, "analyze", side_effect=AssertionError("file retry")
            ),
            patch.object(
                tempfile,
                "TemporaryDirectory",
                side_effect=AssertionError("private source directory"),
            ),
        ):
            plain, review, extra = w.check_review(SOURCE)
            self.assertEqual(plain, [])
            self.assertEqual(review["source"], digest(SOURCE))
            self.assertEqual([r["code"] for r in extra], ["SPX-LINT001"])
            initial = w.proc
            self.assertEqual(w.outline(SOURCE)[0]["id"], "app.main")
            ordinary = w.check(bad)
            self.assertEqual(w.check_review(bad), (ordinary, None, []))
            self.assertEqual(w.status, 1)
            implicit = b"module advice; fn main() -> i64 { 0 }"
            compiler, partial, advisories = w.check_review(implicit)
            self.assertEqual(compiler, w.check(implicit))
            self.assertEqual(len(compiler), partial["compiler_warnings"])
            self.assertEqual(advisories[-1]["code"], "SPX-LINT-INCOMPLETE")
            overflow = SOURCE.replace(b"42;", b"42; " * 257)
            compiler, review, advisories = w.check_review(overflow)
            self.assertEqual(compiler, [])
            self.assertIsNone(review)
            self.assertEqual([r["code"] for r in advisories], ["SPX-LINT-UNAVAILABLE"])
            for i in range(w.frames, 64):
                changed = SOURCE + b"// " + str(i).encode()
                self.assertEqual(w.check_review(changed)[1]["source"], digest(changed))
            self.assertIs(w.proc, initial)
            self.assertEqual((w.items, w.frames, w.status), (64, 64, 1))
            self.assertEqual(w.check_review(SOURCE)[0], [])
            self.assertEqual(initial.returncode, 1)
            self.assertIsNot(w.proc, initial)
            self.assertEqual((w.items, w.frames, w.status), (1, 1, 0))
            w.close()
        self.assertEqual(list(self.root.iterdir()), [])
