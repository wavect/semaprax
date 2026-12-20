"""Bounded local speculative previews against one immutable baseline."""

import argparse
import copy
import json
from pathlib import Path
import subprocess
import sys
import tempfile
from types import MappingProxyType

sys.path.insert(0, str(Path(__file__).resolve().parent))
import edit_packet
import graph_batch as batch_graphs
import preview_edit as preview
from preview_edit import proof_delta as proof_delta
import prove_body
import regression
import review
from regression import require

MAX_REQUESTS = 128
MAX_BATCH = 16
BATCH_INPUT_LIMIT = 8 << 20
WIRE_LIMIT = edit_packet.LIMIT + review.MAX_REPORT + 1024


class Session:
    """Single-threaded, process-local cache; never authorizes or applies an edit."""

    def __init__(
        self,
        compiler,
        before,
        profile,
        scratch,
        max_requests=MAX_REQUESTS,
        *,
        incremental=False,
        _record_graph=None,
    ):
        self._record_graph = _record_graph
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
        require(type(incremental) is bool, "invalid incremental mode")
        self._cache = (
            prove_body._ProofCache() if incremental and profile == "body" else None
        )
        self._cached = None
        saved = tempfile.tempdir
        try:
            tempfile.tempdir = str(self.scratch)
            baseline = self._snapshot(self.before, self.source, self._cache)
            self._check()
            if baseline[0]["status"] == "proved":
                self._cached = baseline
        finally:
            tempfile.tempdir = saved

    @property
    def cached(self):
        return copy.deepcopy(self._cached)

    @property
    def stats(self):
        """Committed incremental work, excluding cold verification and replay."""
        return MappingProxyType((self._cache or prove_body._ProofCache()).stats())

    def _snapshot(self, path, data, cache):
        if cache is not None:
            return preview._body_snapshot(
                self.compiler,
                path,
                data,
                self.binary,
                self.ids,
                cache,
                record=self._record_graph,
            )
        return preview.snapshot(
            self.profile, self.compiler, path, data, self.binary, self.ids
        )

    @staticmethod
    def _session_tools():
        return tuple(
            regression.file_digest(Path(p).resolve())
            for p in (__file__, edit_packet.__file__, batch_graphs.__file__)
        )

    def _check(self, *, compiler=True):
        require(
            review.read(self.before, review.MAX_SOURCE) == self.source
            and (not compiler or regression.file_digest(self.compiler) == self.binary)
            and preview.tools(self.profile) == self.ids
            and self._session_tools() == self.session_tools,
            "input or tool drift",
        )

    def preview_batch(
        self, edits, *, compact=False, max_bytes=review.MAX_REPORT, graph_batch=False
    ):
        """Check independent alternatives as one transaction, without receipt replay."""
        require(
            self.profile == "body"
            and self._cache is not None
            and self._cached is not None,
            "batch needs a proved incremental body baseline",
        )
        require(
            type(edits) in (list, tuple) and 0 < len(edits) <= MAX_BATCH,
            "batch size limit",
        )
        require(self.requests + len(edits) <= self.limit, "session exhausted")
        self.requests += len(edits)
        require(type(compact) is bool and type(graph_batch) is bool, "invalid request")
        require(
            type(max_bytes) is int and 0 < max_bytes <= review.MAX_REPORT,
            "invalid byte budget",
        )

        version = self.version
        candidates = []
        packet_size = source_size = 0
        for row in edits:
            require(type(row) in (tuple, list) and len(row) == 2, "invalid batch item")
            packet, next_version = row
            require(type(packet) is bytes, "invalid request")
            require(
                type(next_version) is int and version < next_version <= (1 << 53) - 1,
                "stale version",
            )
            packet_size += len(packet)
            require(packet_size <= BATCH_INPUT_LIMIT, "batch packet budget")
            candidate = edit_packet.restore(self.source, packet)
            source_size += len(candidate)
            require(source_size <= BATCH_INPUT_LIMIT, "batch source budget")
            candidates.append(candidate)
            version = next_version

        # No partial replies. Share tool checks and transactional cache state
        # only within this single request. A new graph still pins its compiler.
        self._check()
        pending = self._cache.clone()
        saved = tempfile.tempdir
        try:
            tempfile.tempdir = str(self.scratch)
            with tempfile.TemporaryDirectory(dir=self.scratch) as root:
                graphs = None
                if graph_batch:
                    distinct = list(
                        dict.fromkeys(c for c in candidates if c != self.source)
                    )
                    if distinct:
                        graphs = batch_graphs.CompiledGraphs(
                            self.compiler, distinct, self.binary
                        )
                replies = self._batch_rows(
                    Path(root), candidates, pending, compact, max_bytes, graphs
                )
        finally:
            tempfile.tempdir = saved
        self._check()
        self._cache = pending
        self.version = version
        return replies

    def _batch_rows(self, root, candidates, pending, compact, remaining, graphs):
        replies = []
        clear = {}
        staged = []
        for index, candidate in enumerate(candidates):
            if candidate in clear:
                reply = clear[candidate]
            else:
                if candidate == self.source:
                    edit = self._cached
                else:
                    path = root / f"candidate-{index}.spx"
                    path.write_bytes(candidate)
                    staged.append((path, candidate))
                    if graphs is None:
                        edit = self._snapshot(path, candidate, pending)
                    else:
                        edit = preview._body_snapshot(
                            self.compiler,
                            path,
                            candidate,
                            self.binary,
                            self.ids,
                            pending,
                            graphs=graphs,
                            record=self._record_graph,
                        )
                report = preview.compare(
                    self.profile,
                    self.ids,
                    self._cached,
                    edit,
                    contracts=pending.contracts,
                )
                wire = preview.render(report, compact, remaining, None)
                reply = preview.EXIT[report["status"]], wire
                if report["status"] == "clear":
                    clear[candidate] = reply
                del report, edit
            remaining -= len(reply[1])
            require(remaining >= 0, "response limit")
            replies.append(reply)
        for path, candidate in staged:
            require(
                review.read(path, review.MAX_SOURCE) == candidate, "candidate drift"
            )
        return replies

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
        self._check(compiler=not (self._cache is not None and prior is None))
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
                    # Failed requests must not seed future hits or evict proofs.
                    pending = self._cache.clone() if self._cache is not None else None
                    baseline = self._cached
                    if baseline is None:
                        baseline = self._snapshot(self.before, self.source, pending)
                    edit = self._snapshot(path, candidate, pending)
                    report = preview.compare(
                        self.profile,
                        self.ids,
                        baseline,
                        edit,
                        contracts=pending.contracts if pending is not None else None,
                    )
                require(
                    review.read(path, review.MAX_SOURCE) == candidate, "candidate drift"
                )
                self._check()
                wire = preview.render(report, compact, max_bytes, prior)
        finally:
            tempfile.tempdir = saved
        if prior is None:
            self._cache = pending
        self.version = version
        return preview.EXIT[report["status"]], wire


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "before", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--profile", choices=sorted(preview.ENGINES), required=True)
    parser.add_argument(
        "--incremental", action="store_true", help="reuse proved scalar body rows"
    )
    args = parser.parse_args()
    try:
        session = Session(
            args.compiler,
            args.before,
            args.profile,
            args.scratch,
            incremental=args.incremental,
        )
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
