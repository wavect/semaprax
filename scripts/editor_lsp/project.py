"""Authenticated local project navigation. Client URIs never select files."""

from pathlib import Path
import re
import subprocess

from actions import _resident
import modules
from positions import Index, MAX_SOURCE
from projection import digest
from wire import compact, decode, require

_LIMIT = 1 << 20
_DIGEST = re.compile(r"sha256:[a-f0-9]{64}")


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


def _projection(sources, report):
    # Reuse the direct module validator for token boundaries, aliases,
    # nonoverlap and checked call owners. The outer receipt binds paths
    # and source bytes, including one-file manifests.
    texts = [s.decode() for s in sources]
    if report["status"] == "verified":
        request = compact({"modules": texts})
        data = report["projection"]
        require(
            type(data) is dict
            and set(data) == {"functions", "imports", "calls", "identities"}
        )
        return modules.validate(
            sources,
            request,
            {
                "schema": "semaprax.editor-modules.v1",
                "request": digest(request),
                "projection": {
                    key: data[key] for key in ("functions", "imports", "calls")
                },
            },
            _project=True,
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
    require(type(rows) is list and len(rows) == len(expected))
    uris = list(sources)
    spans = [
        (s["doc"], s["start"], s["end"])
        for key in ("calls", "imports")
        for s in projection[key]
    ]
    spans.extend(
        (s["doc"], s["name_start"], s["name_end"]) for s in projection["functions"]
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
    def __init__(self, manifest, report):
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
        require(sum(map(len, self.sources.values())) <= MAX_SOURCE)
        checked = _projection(list(self.sources.values()), report)
        if checked is None:
            require(self.status == "rejected")
            return
        self.identities = _identities(
            report["projection"]["identities"], self.sources, checked
        )
        uris = list(self.sources)
        for row in checked["functions"]:
            ident = row["id"]
            site = dict(
                uri=uris[row["doc"]],
                kind="declaration",
                target=ident,
                start=row["name_start"],
                end=row["name_end"],
                text=row["name"],
                full_start=row["start"],
                full_end=row["end"],
            )
            self.declarations[ident] = site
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
        return all(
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

    def search(self, query, encoding):
        needle = query.casefold()
        results = []
        for site in self.sites:
            if site["kind"] != "declaration":
                continue
            if needle in site["text"].casefold() or needle in site["target"].casefold():
                results.append(
                    dict(
                        name=site["text"],
                        kind=12,
                        containerName=site["target"],
                        location=self.location(site, encoding),
                    )
                )
                if len(results) >= modules.MAX_RESULTS:
                    break
        return results

    def answer(self, docs, encoding, uri, method, params):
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
        context = params.get("context")
        require(
            type(context) is dict and type(context.get("includeDeclaration")) is bool
        )
        if site is None:
            return []
        rows = [
            s
            for s in self.sites
            if s["target"] == site["target"]
            and (context["includeDeclaration"] or s["kind"] == "call")
        ]
        # An incomplete reference list could hide callers. Return all or none.
        if len(rows) > 1024:
            return []
        return [self.location(s, encoding) for s in rows]


def _decode(manifest, rc, raw, previous=None, overlay=False):
    require(
        type(raw) is bytes
        and len(raw) <= _LIMIT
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
    require(report["schema"] == "semaprax.editor-project.v1")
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
            require(previous is not None and not overlay)
            require(
                report["base_revision"] == previous.revision
                and report["graph_digest"] == previous.graph_digest
            )
            require(report["sources"] == [] and report["projection"] is None)
            return previous
        require(status == "verified" and _DIGEST.fullmatch(report["graph_digest"]))
    return Snapshot(manifest, report)


class Project:
    def __init__(self, manifest):
        self.manifest = Path(manifest)
        require(self.manifest.is_absolute())
        self._base = None
        self._last = None

    def _invoke(self, worker, *args, data=b""):
        compiler, scratch = worker.compiler, worker.scratch
        _resident.regular(compiler)
        require(scratch.is_absolute() and scratch.is_dir() and len(data) <= _LIMIT)
        return _resident.invoke(
            [
                str(compiler),
                "check",
                str(self.manifest),
                "--editor-project",
                *args,
                "--json",
            ],
            data,
            scratch,
            _LIMIT,
        )

    def read(self, server):
        """Authenticate disk every time. Never return the old answer on failure."""
        try:
            flags = ("--if-revision", self._base.revision) if self._base else ()
            rc, raw = self._invoke(server.worker, *flags)
            base = _decode(self.manifest, rc, raw, self._base)
            if self._base is not base:
                self._base = base
                self._last = None
            expected = dict(base.sources)
            overlays = []
            for uri, source in base.sources.items():
                doc = server.docs.get(uri)
                if doc is not None and doc.blocked:
                    return base
                if doc is None or doc.source == source:
                    continue
                expected[uri] = doc.source
                overlays.append(
                    {"path": base.paths[uri], "source": doc.source.decode()}
                )
            if not overlays:
                self._last = None
                return base
            if self._last is not None and self._last.sources == expected:
                return self._last
            require(sum(map(len, expected.values())) <= MAX_SOURCE)
            data = compact(
                {
                    "schema": "semaprax.project-overlay.v1",
                    "base_revision": base.revision,
                    "overlays": overlays,
                }
            )
            rc, raw = self._invoke(server.worker, "--overlay", data=data)
            result = _decode(self.manifest, rc, raw, overlay=True)
            require(result.base_revision == base.revision)
            require(
                list(result.sources) == list(expected) and result.sources == expected
            )
            self._last = result
            return result
        except (
            ValueError,
            KeyError,
            TypeError,
            RecursionError,
            OverflowError,
            OSError,
            subprocess.SubprocessError,
        ):
            self._base = self._last = None
            return None

    def refresh(self, server):
        import project_reports

        return project_reports.refresh(self.read(server), server)
