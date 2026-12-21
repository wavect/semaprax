"""Bounded local speculative previews against one immutable baseline."""

import argparse
import copy
from contextlib import ExitStack, contextmanager
from contextvars import ContextVar
import hashlib
import io
import os
import json
from pathlib import Path
import subprocess
import sys
import tempfile
from types import MappingProxyType

sys.path.insert(0, str(Path(__file__).resolve().parent))
import edit_packet
import multi_edit
import graph_batch as batch_graphs
import preview_edit as preview
import preview_worker
from preview_edit import proof_delta as proof_delta
import prove_body
import regression
import review
from regression import require

MAX_REQUESTS = 128
MAX_BATCH = 16
BATCH_INPUT_LIMIT = 8 << 20
WIRE_LIMIT = edit_packet.LIMIT + review.MAX_REPORT + 1024


# Bound the total payload kept in a lexical acceleration scope. The session
# itself never stores these bytes or accepts an externally supplied identity.
_MAX_PINNED = 256 << 20
_MIN_PINNED = 1 << 20
_CHUNK = 512 << 10
_accelerated = ContextVar("accelerated_preview", default=None)


class _ReadStats:
    def __init__(self):
        self._active = True
        self._counts = dict(bytes=0, files=0, hits=0, compared_bytes=0, fallbacks=0)

    @property
    def active(self):
        return self._active

    def stats(self):
        return self._counts.copy()


class _ToolReads:
    def __init__(self):
        self.metrics = _ReadStats()
        self._entries = {}
        self._buffer = bytearray()
        self._remaining = _MAX_PINNED
        self._priming = True
        self.worker = None

    def digest(self, path, stream):
        require(self.metrics.active, "closed tool read scope")
        counts = self.metrics._counts
        if path in self._entries:
            digest, chunks = self._entries[path]
            for chunk in chunks:
                # Reuse a single bounded buffer for complete file blocks.
                # A short read must fail even if the buffer tail still matches.
                if len(chunk) == _CHUNK and type(stream) is io.BufferedReader:
                    if not self._buffer:
                        self._buffer = bytearray(_CHUNK)
                    require(
                        stream.readinto(self._buffer) == len(chunk)
                        and self._buffer == chunk,
                        "tool byte drift",
                    )
                else:
                    require(stream.read(len(chunk)) == chunk, "tool byte drift")
            require(stream.read(1) == b"", "tool length drift")
            counts["hits"] += 1
            counts["compared_bytes"] += sum(map(len, chunks))
            return digest
        if self._priming:
            # Size decides whether a file fits. It never authenticates the file.
            size = os.fstat(stream.fileno()).st_size
            if _MIN_PINNED <= size <= self._remaining:
                state = hashlib.sha256()
                parts = []
                for offset in range(0, size, _CHUNK):
                    length = min(_CHUNK, size - offset)
                    raw = stream.read(length)
                    require(len(raw) == length, "short tool read")
                    state.update(raw)
                    parts.append(raw)
                require(stream.read(1) == b"", "tool size changed during pin")
                digest = "sha256:" + state.hexdigest()
                self._entries[path] = digest, tuple(parts)
                self._remaining -= size
                counts["bytes"] += size
                counts["files"] += 1
                return digest
        else:
            counts["fallbacks"] += 1
        return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()

    def freeze(self):
        self._entries = MappingProxyType(self._entries)
        self._priming = False

    def close(self):
        self._entries = {}
        self._buffer.clear()
        self.metrics._active = False

    @contextmanager
    def checking(self):
        require(self.metrics.active, "closed tool read scope")
        token = review._tool_reads.set(self)
        route = review._preview_worker.set(self.worker)
        try:
            yield
        except BaseException:
            self.close()
            if self.worker is not None:
                self.worker.abort()
            raise
        finally:
            review._preview_worker.reset(route)
            review._tool_reads.reset(token)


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
            for p in (
                __file__,
                edit_packet.__file__,
                multi_edit.__file__,
                batch_graphs.__file__,
            )
        )

    def _check(self, *, compiler=True):
        require(
            review.read(self.before, review.MAX_SOURCE) == self.source
            and (not compiler or regression.file_digest(self.compiler) == self.binary)
            and preview.tools(self.profile) == self.ids
            and self._session_tools() == self.session_tools,
            "input or tool drift",
        )

    @contextmanager
    def accelerated(self):
        """Re-read every tool byte while avoiding repeated hashes of large files."""
        require(
            self._cached is not None and self._cache is not None,
            "acceleration requires a proved incremental body baseline",
        )
        require(_accelerated.get() is None, "nested preview acceleration")
        reads = _ToolReads()
        token = _accelerated.set((self, reads))
        try:
            # The first full SHA-256 inventory must match the existing session
            # before any fast comparison can use the retained byte strings.
            with reads.checking():
                self._check()
            reads.freeze()
            yield reads.metrics
        finally:
            reads.close()
            _accelerated.reset(token)

    @classmethod
    @contextmanager
    def open_resident(cls, compiler, before, scratch):
        """Use one worker from the first baseline graph through the last batch."""
        require(_accelerated.get() is None, "nested preview acceleration")
        compiler, before, scratch = map(Path, (compiler, before, scratch))
        require(
            compiler.is_absolute()
            and compiler.is_file()
            and scratch.is_absolute()
            and scratch.is_dir()
            and before.is_absolute()
            and before.is_file(),
            "private absolute scratch and absolute source required",
        )
        reads = _ToolReads()
        with ExitStack() as stack:
            stack.callback(reads.close)
            # Check every byte on both sides of startup. Keep only the worker
            # alive across yield, never the temporary digest or routing context.
            with reads.checking():
                binary = regression.file_digest(compiler)
                worker = stack.enter_context(
                    preview_worker.start(
                        compiler,
                        binary,
                        scratch,
                        reads.metrics._counts,
                        # Inventory the solver during the worker's first graph.
                        # The first exchange still waits and rechecks every byte.
                        defer_ready=True,
                    )
                )
            reads.worker = worker
            with reads.checking():
                session = cls(compiler, before, "body", scratch, incremental=True)
                require(
                    session.binary == binary and session._cached is not None,
                    "worker requires a proved baseline with the pinned compiler",
                )
                worker.check()
            reads.freeze()
            token = _accelerated.set((session, reads))
            try:
                yield session, reads.metrics
            finally:
                _accelerated.reset(token)
                reads.worker = None

    @contextmanager
    def resident(self):
        """Use the selected compiler process for this session's fresh batches."""
        with (
            self.accelerated() as metrics,
            preview_worker.start(
                self.compiler, self.binary, self.scratch, metrics._counts
            ) as worker,
        ):
            reads = _accelerated.get()[1]
            reads.worker = worker
            try:
                yield metrics
            finally:
                reads.worker = None

    def preview_batch(
        self, edits, *, compact=False, max_bytes=review.MAX_REPORT, graph_batch=False
    ):
        """Check independent alternatives as one transaction, without receipt replay."""
        active = _accelerated.get()
        if active is not None and active[0] is self:
            with active[1].checking():
                require(
                    active[1].worker is None or graph_batch is False,
                    "worker requires separate graphs",
                )
                return self._preview_batch(edits, compact, max_bytes, graph_batch)
        return self._preview_batch(edits, compact, max_bytes, graph_batch)

    def _preview_batch(self, edits, compact, max_bytes, graph_batch):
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
            candidate = multi_edit.restore(self.source, packet)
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
        worker = review._preview_worker.get()
        if worker is not None:
            worker.check()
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
        candidate = multi_edit.restore(self.source, packet)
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
