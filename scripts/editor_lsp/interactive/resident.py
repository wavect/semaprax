"""Checked source and advisory lint from a single resident editor exchange."""

import subprocess

from lint_support import lint_evidence
from positions import Index
from wire import compact, decode, require
import worker


def _receipt(reply, request, source):
    """Validate both projections before accepting any part of the frame."""
    doc = decode(reply[:-1])
    require(type(doc) is dict and set(doc) == {"schema", "request", "items", "review"})
    require(doc["schema"] == "semaprax.editor-lint.v1")
    # Keep one validator for diagnostics, including the exact submitted
    # bytes, required aggregate status, source locations and diagnostic types.
    verdict = dict(
        schema="semaprax.check-verdict.v1", request=doc["request"], items=doc["items"]
    )
    status, rows = worker._diagnostics(compact(verdict), request, source)
    review = doc["review"]
    if status:
        require(review is None)
        return status, (rows, None, []), None
    if review is None:
        return status, (rows, None, [lint_evidence._row("SPX-LINT-UNAVAILABLE")]), None
    index = Index(source)
    checked, additional = lint_evidence._validate(
        compact(review) + b"\n", source, index
    )
    require(checked["compiler_warnings"] == len(rows))
    return status, (rows, checked, additional), index


class ReviewWorker(worker.Worker):
    """Share one session and its budgets with ordinary checks and projections."""

    def check_review(self, source: bytes) -> tuple[list, dict | None, list]:
        return self._check_review_indexed(source)[0]

    def _check_review_indexed(self, source):
        if self.closed:
            raise ValueError("worker closed")
        try:
            require(type(source) is bytes and len(source) <= worker.SOURCE_LIMIT)
            request = compact({"lintReview": source.decode("utf-8")})
            require(len(request) <= worker.FRAME_LIMIT)
            wire = request + b"\n"
            # A lint request consumes one frame and one source. Reserve the
            # largest possible reply before handing the frame to the compiler.
            if self.proc is not None and (
                self.frames >= 64
                or self.items >= 128
                or self.sent + len(wire) > worker.SESSION_INPUT
                or self.received > worker.SESSION_OUTPUT - worker.REPLY_LIMIT
            ):
                self._finish()
            if self.proc is None:
                self.start()
            reply = self._exchange(wire)
            status, result, index = _receipt(reply, request, source)
            self.frames += 1
            self.items += 1
            self.sent += len(wire)
            self.received += len(reply)
            self.status = max(self.status, status)
            return result, index
        except (
            OSError,
            ValueError,
            TypeError,
            KeyError,
            OverflowError,
            RecursionError,
            subprocess.SubprocessError,
        ) as exc:
            self.abort()
            raise ValueError("resident lint worker failed") from exc
