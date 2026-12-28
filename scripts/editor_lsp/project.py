"""Authenticated local project navigation. Client URIs never select files."""

from pathlib import Path
import posixpath
import re
import subprocess
from urllib.parse import unquote_to_bytes, urlsplit

from actions import _resident
import modules
from positions import Index, MAX_SOURCE
from projection import digest
from wire import compact, decode, require

_LIMIT = 1 << 20
_DIGEST = re.compile(r"sha256:[a-f0-9]{64}")


def _local_uri_path(uri):
    """Compare URI spellings lexically; never access a client-selected path."""
    try:
        parts = urlsplit(uri)
        if (
            parts.scheme.lower() != "file"
            or parts.netloc.lower() not in ("", "localhost")
            or parts.query
            or parts.fragment
            or not parts.path.startswith("/")
            or re.search(r"%(?![0-9a-fA-F]{2})", parts.path)
        ):
            return None
        path = unquote_to_bytes(parts.path)
        return posixpath.normpath(b"/" + path.lstrip(b"/"))
    except (TypeError, ValueError, UnicodeError):
        return None


def _has_member_alias(sources, docs):
    members = {_local_uri_path(uri) for uri in sources}
    members.discard(None)
    return any(uri not in sources and _local_uri_path(uri) in members for uri in docs)


def _path(row):
    require(type(row) is dict and set(row) == {"path", "source", "sha256"})
    path = row["path"]
    require(
        type(path) is str and 0 < len(path.encode()) <= 240 and path.endswith(".spx")
    )
    require(path.isprintable() and "\\" not in path and ":" not in path)
    require(not {"", ".", ".."}.intersection(path.split("/")))
    require(type(row["source"]) is str)
    source = row["source"].encode()
    require(row["sha256"] == digest(source))
    return path, source


def _projection(sources, report, wide, contracts=False):
    # Reuse the direct module validator for token boundaries, aliases,
    # nonoverlap and checked call owners. The outer receipt binds paths
    # and source bytes, including one-file manifests.
    texts = [s.decode() for s in sources]
    if report["status"] == "verified":
        request = compact({"modules": texts})
        data = report["projection"]
        members = type(data) is dict and "records" in data
        rows = {"functions", "imports", "calls"} | ({"records"} if members else set())
        require(
            type(data) is dict
            and set(data)
            == rows | {"identities"} | ({"contracts"} if contracts else set())
        )
        return modules.validate(
            sources,
            request,
            {
                "schema": "semaprax.editor-modules.v1",
                "request": digest(request),
                "projection": {key: data[key] for key in sorted(rows)},
            },
            _project=True,
            _wide=wide,
            _members=members,
        )
    request = compact({"moduleReview": texts})
    modules.validate_review(
        sources,
        request,
        {
            "schema": "semaprax.editor-module-review.v1",
            "request": digest(request),
            "projection": None,
            "diagnostics": report["diagnostics"],
        },
        _project=True,
        _wide=wide,
    )
    return None


def _literal(token):
    """The ID grammar uses SEMAPRAX scalar escapes, including \\\\u{...}."""
    text = token.decode()
    require(len(text) >= 3 and text[0] == text[-1] == '"')
    body = text[1:-1]
    require(
        re.fullmatch(r"""(?:[^"\\\r\n]|\\(?:["'\\]|u\{[0-9a-fA-F]{1,6}\}))*""", body)
    )

    def scalar(match):
        value = match[0]
        return value[1] if len(value) == 2 else chr(int(value[3:-1], 16))

    return re.sub(r"""\\(?:["'\\]|u\{[0-9a-fA-F]{1,6}\})""", scalar, body)


def _identities(rows, sources, projection):
    # ID strings are selectors only. They are never additional references.
    expected = [
        (f["doc"], f["name_start"], "declaration_id", f["id"])
        for f in projection["functions"]
    ]
    expected.extend(
        (r["doc"], r["start"], "import_id", r["target"]) for r in projection["imports"]
    )
    require(type(rows) is list)
    laws = set()
    if "records" in projection:
        # A law source declares no function. Its rows name the subject of a law.
        ids = {f["id"] for f in projection["functions"]}
        subjects = [
            row for row in rows if type(row) is dict and row["kind"] == "law_subject"
        ]
        for row in subjects:
            require(type(row["doc"]) is int and 0 <= row["doc"] < len(sources))
            require(row["target"] in ids and type(row["end"]) is int)
            laws.add(row["doc"])
            expected.append((row["doc"], row["end"], "law_subject", row["target"]))
        used = {f["doc"] for f in projection["functions"] + projection["imports"]}
        require(not laws & used)
    require(len(rows) == len(expected))
    uris = list(sources)
    spans = [
        (s["doc"], s["start"], s["end"])
        for key in ("calls", "imports")
        for s in projection[key]
    ]
    spans.extend(
        (s["doc"], s["name_start"], s["name_end"])
        for s in projection["functions"] + projection.get("records", [])
    )
    previous = (-1, -1)
    result = []
    for row, (slot, name_start, kind, target) in zip(
        rows, sorted(expected), strict=True
    ):
        require(
            type(row) is dict and set(row) == {"doc", "kind", "target", "start", "end"}
        )
        require(
            type(row["doc"]) is int
            and row["doc"] == slot
            and row["kind"] == kind
            and row["target"] == target
        )
        start, end = row["start"], row["end"]
        require(
            type(start) is int and type(end) is int and 0 <= start < end <= name_start
        )
        require((slot, start) > previous and end - start <= 1024)
        previous = (slot, name_start)
        uri = uris[slot]
        source = sources[uri]
        require(_literal(source[start:end]) == target)
        tail = re.sub(rb"//[^\n]*|\s+", b"", source[end:name_start])
        if kind == "law_subject":
            require(source[:start].rstrip().endswith(b"contract"))
        else:
            require(
                tail == b")fn"
                if kind == "declaration_id"
                else re.fullmatch(rb"\)from[A-Za-z_][A-Za-z0-9_.]*as", tail)
            )
        spans.append((slot, start, end))
        result.append(
            dict(uri=uri, kind=kind, target=target, text=target, start=start, end=end)
        )
    spans.sort()
    require(all(a[0] != b[0] or a[2] <= b[1] for a, b in zip(spans, spans[1:])))
    return result


class Snapshot:
    def __init__(self, manifest, report, wide=False, contracts=False):
        self.contracts = None
        self.base_revision = report["base_revision"]
        self.revision = report["project_revision"]
        self.graph_digest = report["graph_digest"]
        self.status = report["status"]
        self.diagnostics = report["diagnostics"]
        self.sources = {}
        self.paths = {}
        self._indexes = {}
        self.sites = []
        self.identities = []
        self.declarations = {}
        require(type(report["sources"]) is list and 1 <= len(report["sources"]) <= 16)
        previous = ""
        for row in report["sources"]:
            path, source = _path(row)
            require(path > previous)
            previous = path
            uri = (manifest.parent / path).as_uri()
            require(len(uri.encode()) <= 4096 and uri not in self.sources)
            self.sources[uri] = source
            self.paths[uri] = path
        require(
            sum(map(len, self.sources.values())) <= ((2 << 20) if wide else MAX_SOURCE)
        )
        checked = self.projection = _projection(
            list(self.sources.values()), report, wide, contracts
        )
        if checked is None:
            require(self.status == "rejected")
            return
        self.identities = _identities(
            report["projection"]["identities"], self.sources, checked
        )
        if contracts:
            import project_contracts

            self.contracts = project_contracts.validate(
                self.sources, checked["functions"], report["projection"]["contracts"]
            )
        uris = list(self.sources)
        functions = [(row, 6 if "owner" in row else 12) for row in checked["functions"]]
        records = [(row, 23) for row in checked.get("records", [])]
        for row, symbol in functions + records:
            ident = row["id"]
            site = dict(
                uri=uris[row["doc"]],
                kind="declaration",
                symbol=symbol,
                target=ident,
                start=row["name_start"],
                end=row["name_end"],
                text=row["name"],
                full_start=row["start"],
                full_end=row["end"],
            )
            self.declarations[ident] = site
            # A record is a caller only. Its name is no site of a function.
            if symbol != 23:
                self.sites.append(site)
        for kind, key in (("alias", "imports"), ("call", "calls")):
            for row in checked[key]:
                site = dict(
                    uri=uris[row["doc"]],
                    kind=kind,
                    target=row["target"],
                    start=row["start"],
                    end=row["end"],
                    text=row["name"],
                )
                if kind == "call":
                    site["caller"] = row["caller"]
                self.sites.append(site)
        self.sites.sort(key=lambda s: (s["uri"], s["start"]))

    def agrees(self, docs):
        return not _has_member_alias(self.sources, docs) and all(
            not doc.blocked and doc.source == self.sources[uri]
            for uri, doc in docs.items()
            if uri in self.sources
        )

    def index(self, uri, encoding):
        key = (uri, encoding)
        if key not in self._indexes:
            self._indexes[key] = Index(self.sources[uri], encoding)
        return self._indexes[key]

    def select(self, uri, encoding, position):
        offset = self.index(uri, encoding).offset(position)
        return next(
            (
                s
                for items in (self.sites, self.identities)
                for s in items
                if s["uri"] == uri and s["start"] <= offset < s["end"]
            ),
            None,
        )

    def location(self, site, encoding):
        uri = site["uri"]
        return {
            "uri": uri,
            "range": self.index(uri, encoding).range(site["start"], site["end"]),
        }

    def search(self, query, encoding, *, limit=modules.MAX_RESULTS):
        needle = query.casefold()
        results = []
        for site in self.sites:
            if site["kind"] != "declaration":
                continue
            if needle in site["text"].casefold() or needle in site["target"].casefold():
                results.append(
                    dict(
                        name=site["text"],
                        kind=site["symbol"],
                        containerName=site["target"],
                        location=self.location(site, encoding),
                    )
                )
                if len(results) >= limit:
                    break
        return results

    def answer(self, docs, encoding, uri, method, params):
        if self.contracts is not None and method in (
            "textDocument/hover",
            "semaprax/contract",
        ):
            import project_contracts

            return project_contracts.answer(self, docs, encoding, uri, method, params)
        if method not in ("textDocument/definition", "textDocument/references"):
            import project_calls

            return project_calls.answer(self, docs, encoding, uri, method, params)
        site = self.select(uri, encoding, params.get("position"))
        if method == "textDocument/definition":
            return (
                self.location(self.declarations[site["target"]], encoding)
                if site
                else None
            )
        return self.references(site, encoding, params)

    def references(self, site, encoding, params, *, limit=1024, strict=False):
        context = params.get("context")
        require(
            type(context) is dict and type(context.get("includeDeclaration")) is bool
        )
        if site is None:
            return []
        rows = []
        for candidate in self.sites:
            if candidate["target"] != site["target"] or (
                not context["includeDeclaration"] and candidate["kind"] != "call"
            ):
                continue
            rows.append(candidate)
            if len(rows) > limit:
                if strict:
                    raise ValueError("reference result limit")
                return []
        return [self.location(row, encoding) for row in rows]


def _decode(
    manifest, rc, raw, previous=None, overlay=False, *, wide=False, contracts=False
):
    require(
        type(raw) is bytes
        and len(raw) <= (_LIMIT * 8 if wide else _LIMIT)
        and raw.endswith(b"\n")
        and raw.count(b"\n") == 1
    )
    report = decode(raw)
    require(
        type(report) is dict
        and set(report)
        == {
            "schema",
            "status",
            "base_revision",
            "project_revision",
            "graph_digest",
            "sources",
            "projection",
            "diagnostics",
        }
    )
    require(
        report["schema"]
        == ("semaprax.editor-project.v2" if wide else "semaprax.editor-project.v1")
    )
    require(_DIGEST.fullmatch(report["base_revision"]))
    status = report["status"]
    if status == "rejected":
        require(rc == 1 and overlay and report["projection"] is None)
        require(report["project_revision"] is None and report["graph_digest"] is None)
        require(report["diagnostics"])
    else:
        require(rc == 0 and report["diagnostics"] == [])
        require(_DIGEST.fullmatch(report["project_revision"]))
        if not overlay:
            require(report["base_revision"] == report["project_revision"])
        if status == "unchanged":
            require(
                previous is not None
                and not overlay
                and (previous.contracts is not None) == contracts
            )
            require(
                report["base_revision"] == previous.revision
                and report["graph_digest"] == previous.graph_digest
            )
            require(report["sources"] == [] and report["projection"] is None)
            return previous
        require(status == "verified" and _DIGEST.fullmatch(report["graph_digest"]))
    return Snapshot(manifest, report, wide, contracts)


_FAILURES = (
    ValueError,
    KeyError,
    TypeError,
    RecursionError,
    OverflowError,
    OSError,
    subprocess.SubprocessError,
)


class Project:
    def __init__(
        self,
        manifest,
        *,
        wide=False,
        resident=False,
        contracts=False,
        prepared=None,
        worker=None,
    ):
        self.manifest = Path(manifest)
        require(self.manifest.is_absolute())
        self.contracts = contracts
        self.wide = wide
        self.resident = resident
        self.limit = 8 * _LIMIT if wide else _LIMIT
        self._session = None
        self._base = self._last = None
        if prepared is not None:
            require(resident and worker is not None)
            from project_session import ProjectSession

            self._session = ProjectSession(
                worker.compiler,
                worker.scratch,
                self.manifest,
                wide,
                contracts=contracts,
            )
            self._session.start(prepared)

    def close(self):
        self._base = self._last = None
        if self._session is not None:
            self._session.abort()
            self._session = None

    def _invoke(self, worker, *args, data=b"", allow_reopen=False):
        compiler, scratch = worker.compiler, worker.scratch
        _resident.regular(compiler)
        require(scratch.is_absolute() and scratch.is_dir() and len(data) <= self.limit)
        if self.resident:
            from project_session import ProjectSession, Drift

            if self._session is None:
                self._session = ProjectSession(
                    compiler,
                    scratch,
                    self.manifest,
                    self.wide,
                    contracts=self.contracts,
                )
            if data:
                return self._session.request(data)
            request = {"op": "base"}
            if args:
                request["if_revision"] = args[1]
            try:
                return self._session.request(compact(request))
            except Drift:
                self._base = self._last = None
                if not allow_reopen:
                    raise
                return self._session.request(compact({"op": "reopen"}))
        return _resident.invoke(
            [
                str(compiler),
                "check",
                str(self.manifest),
                "--editor-project",
                *(["--contracts"] if self.contracts else []),
                *(["--wide"] if self.wide else []),
                *args,
                "--json",
            ],
            data,
            scratch,
            self.limit,
        )

    def _disk(self, server, *, allow_reopen):
        flags = ("--if-revision", self._base.revision) if self._base else ()
        rc, raw = self._invoke(server.worker, *flags, allow_reopen=allow_reopen)
        return _decode(
            self.manifest, rc, raw, self._base, wide=self.wide, contracts=self.contracts
        )

    def _candidate(self, server, base, expected):
        require(list(expected) == list(base.sources))
        require(
            all(type(s) is bytes and len(s) <= MAX_SOURCE for s in expected.values())
        )
        require(
            sum(map(len, expected.values())) <= ((2 << 20) if self.wide else MAX_SOURCE)
        )
        overlays = [
            {"path": base.paths[uri], "source": source.decode()}
            for uri, source in expected.items()
            if source != base.sources[uri]
        ]
        if not overlays:
            return base
        data = compact(
            {
                "schema": "semaprax.project-overlay.v2"
                if self.wide
                else "semaprax.project-overlay.v1",
                "base_revision": base.revision,
                "overlays": overlays,
            }
        )
        rc, raw = self._invoke(server.worker, "--overlay", data=data)
        result = _decode(
            self.manifest,
            rc,
            raw,
            overlay=True,
            wide=self.wide,
            contracts=self.contracts,
        )
        require(result.base_revision == base.revision)
        require(list(result.sources) == list(expected) and result.sources == expected)
        return result

    def authenticate_rename(self, server, snapshot):
        """Recheck the compiler-authenticated disk revision without reopening it."""
        try:
            require(
                snapshot is (self._last or self._base) and snapshot.agrees(server.docs)
            )
            base = self._disk(server, allow_reopen=False)
            require(
                base.revision == snapshot.base_revision and base.paths == snapshot.paths
            )
            require(
                base.sources == self._base.sources
                and base.graph_digest == self._base.graph_digest
            )
            return True
        except _FAILURES:
            self.close()
            return False

    def repair_base(self, snapshot):
        """Return a seed for proposing call repairs, never a fallback answer."""
        require(
            snapshot is self._last
            and snapshot.status == "rejected"
            and self._base is not None
            and snapshot.base_revision == self._base.revision
            and snapshot.paths == self._base.paths
            and list(snapshot.sources) == list(self._base.sources)
        )
        return self._base

    def check_insertion(self, server, snapshot, uri, offset, text):
        """Speculatively check one insertion against all rejected overlay bytes."""
        try:
            base = self.repair_base(snapshot)
            require(uri in server.docs and uri in snapshot.sources)
            source = snapshot.sources[uri]
            require(type(offset) is int and 0 <= offset <= len(source))
            require(type(text) is str and 0 < len(text.encode()) <= 4096)
            require(self.authenticate_rename(server, snapshot))
            expected = dict(snapshot.sources)
            expected[uri] = source[:offset] + text.encode() + source[offset:]
            candidate = self._candidate(server, base, expected)
            require(
                candidate.base_revision == snapshot.base_revision
                and list(candidate.sources) == list(expected)
                and candidate.sources == expected
            )
            return candidate if candidate.status == "verified" else None
        except _FAILURES:
            self.close()
            return None

    def check_candidate(self, server, snapshot, expected):
        """Reauthenticate even a return to disk. Never install speculative results."""
        try:
            require(snapshot is (self._last or self._base) and snapshot is not None)
            require(snapshot.status == "verified" and snapshot.agrees(server.docs))
            base = self._disk(server, allow_reopen=False)
            require(
                base.revision == snapshot.base_revision and base.paths == snapshot.paths
            )
            require(
                base.sources == self._base.sources
                and base.graph_digest == self._base.graph_digest
            )
            result = self._candidate(server, base, expected)
            return result if result.status == "verified" else None
        except _FAILURES:
            self.close()
            return None

    def read(self, server):
        """Authenticate disk every time. Never return the old answer on failure."""
        try:
            base = self._disk(server, allow_reopen=True)
            if self._base is not base:
                self._base = base
                self._last = None
            if _has_member_alias(base.sources, server.docs):
                self._last = None
                return None
            expected = dict(base.sources)
            for uri in base.sources:
                doc = server.docs.get(uri)
                if doc is not None:
                    if doc.blocked:
                        self._last = None
                        return base
                    expected[uri] = doc.source
            if expected == base.sources:
                self._last = None
                return base
            if self._last is None or self._last.sources != expected:
                self._last = self._candidate(server, base, expected)
            return self._last
        except _FAILURES:
            self.close()
            return None

    def refresh(self, server):
        import project_reports

        return project_reports.refresh(self.read(server), server)
