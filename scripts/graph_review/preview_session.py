"""Bounded local speculative previews against one immutable baseline."""

import argparse
import copy
import json
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import against
import edit_packet
import preview_edit as preview
import proof_delta
import regression
import review
from regression import require

MAX_REQUESTS = 128
WIRE_LIMIT = edit_packet.LIMIT + review.MAX_REPORT + 1024


class Session:
    """Single-threaded, process-local cache; never authorizes or applies an edit."""

    def __init__(self, compiler, before, profile, scratch, max_requests=MAX_REQUESTS):
        self.compiler, self.before, self.scratch = map(
            Path, (compiler, before, scratch)
        )
        require(profile in preview.ENGINES, "unknown profile")
        require(
            self.scratch.is_absolute() and self.scratch.is_dir(),
            "private absolute scratch required",
        )
        require(
            type(max_requests) is int and 0 < max_requests <= MAX_REQUESTS,
            "invalid request limit",
        )
        self.profile, self.limit = profile, max_requests
        self.version = -1
        self.requests = 0
        self.source = review.read(self.before, review.MAX_SOURCE)
        self.source.decode("utf-8")
        self.ids = preview.tools(profile)
        self.binary = regression.file_digest(self.compiler)
        self.session_tools = self._session_tools()
        self.cached = None
        saved = tempfile.tempdir
        try:
            tempfile.tempdir = str(self.scratch)
            baseline = preview.snapshot(
                profile, self.compiler, self.before, self.source, self.binary, self.ids
            )
            self._check()
            if baseline[0]["status"] == "proved":
                self.cached = baseline
        finally:
            tempfile.tempdir = saved

    @staticmethod
    def _session_tools():
        return tuple(
            regression.file_digest(Path(p).resolve())
            for p in (__file__, edit_packet.__file__)
        )

    def _check(self):
        require(
            review.read(self.before, review.MAX_SOURCE) == self.source
            and regression.file_digest(self.compiler) == self.binary
            and preview.tools(self.profile) == self.ids
            and self._session_tools() == self.session_tools,
            "input or tool drift",
        )

    def preview(
        self, packet, version, compact=False, max_bytes=review.MAX_REPORT, prior=None
    ):
        require(
            type(version) is int and self.version < version <= (1 << 53) - 1,
            "stale version",
        )
        require(self.requests < self.limit, "session exhausted")
        self.requests += 1
        require(type(packet) is bytes and type(compact) is bool, "invalid request")
        require(
            type(max_bytes) is int and 0 < max_bytes <= review.MAX_REPORT,
            "invalid byte budget",
        )
        require(
            prior is None or (type(prior) is bytes and len(prior) <= review.MAX_REPORT),
            "invalid receipt",
        )
        self._check()
        candidate = edit_packet.restore(self.source, packet)
        saved = tempfile.tempdir
        try:
            tempfile.tempdir = str(self.scratch)
            with tempfile.TemporaryDirectory(dir=self.scratch) as root:
                path = Path(root) / "candidate.spx"
                path.write_bytes(candidate)
                if prior is not None:
                    report = preview.generate(
                        self.compiler, self.before, path, self.profile
                    )
                else:
                    old, left, base = (
                        copy.deepcopy(self.cached)
                        if self.cached is not None
                        else preview.snapshot(
                            self.profile,
                            self.compiler,
                            self.before,
                            self.source,
                            self.binary,
                            self.ids,
                        )
                    )
                    new, right, edit = preview.snapshot(
                        self.profile,
                        self.compiler,
                        path,
                        candidate,
                        self.binary,
                        self.ids,
                    )
                    delta = proof_delta.compare(self.profile, old, left, new, right)
                    relation = dict(status="unchecked")
                    if self.profile == "body":
                        _, a, x = base
                        _, b, y = edit
                        relation = against.compare(a, b, x != y, False)
                    report = dict(
                        schema="semaprax.edit-preview.v1",
                        authority="none",
                        profile=self.profile,
                        status=preview.decision(
                            new["status"], delta["counts"], relation["status"]
                        ),
                        tools=self.ids,
                        before=old,
                        after=new,
                        contracts=relation,
                        delta=delta,
                    )
                require(
                    review.read(path, review.MAX_SOURCE) == candidate, "candidate drift"
                )
                self._check()
                wire = preview.render(report, compact, max_bytes, prior)
        finally:
            tempfile.tempdir = saved
        self.version = version
        return preview.EXIT[report["status"]], wire


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "before", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--profile", choices=sorted(preview.ENGINES), required=True)
    args = parser.parse_args()
    try:
        session = Session(args.compiler, args.before, args.profile, args.scratch)
        for _ in range(MAX_REQUESTS):
            line = sys.stdin.buffer.readline(WIRE_LIMIT + 1)
            if not line:
                return 0
            require(
                len(line) <= WIRE_LIMIT and line.endswith(b"\n"), "request size limit"
            )
            row = json.loads(line.decode("utf-8"))
            require(review.encode(row) == line, "noncanonical request")
            require(
                type(row) is list
                and len(row) == 6
                and row[0] == "spx.preview-session.v1",
                "invalid request",
            )
            _, version, packet, compact, budget, prior = row
            packet = review.encode(packet)
            receipt = None if prior is None else review.encode(prior)
            code, wire = session.preview(packet, version, compact, budget, receipt)
            sys.stdout.buffer.write(
                review.encode(
                    ["spx.preview-session.v1", version, code, json.loads(wire)]
                )
            )
            sys.stdout.buffer.flush()
        return 0
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        ArithmeticError,
        ImportError,
        RecursionError,
        subprocess.SubprocessError,
    ) as error:
        print(f"Session refused. {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
