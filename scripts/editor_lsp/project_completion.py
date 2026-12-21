"""Recheck one direct callee replacement at a time against the whole project."""

import module_completion
import module_signatures
import modules
from project_rename import _inventory, _shifted_ids, _stamp
from wire import require

# Preserve the ordinary 16 x 256 KiB work budget for --project-wide too.
MAX_CANDIDATE_BYTES = 4 << 20


def answer(server, snapshot, uri, params):
    try:
        stamp = _stamp(snapshot, server.docs)
        identifier = params["textDocument"]
        require(identifier["uri"] == uri and uri in stamp)
        if "version" in identifier:
            require(
                type(identifier["version"]) is int
                and identifier["version"] == stamp[uri][0]
            )
        report = _inventory(snapshot)
        uris = list(snapshot.sources)
        sources = list(snapshot.sources.values())
        doc = uris.index(uri)
        index = snapshot.index(uri, server.encoding)
        offset = index.offset(params["position"])
        hits = [
            row
            for row in report["calls"]
            if row["doc"] == doc and row["start"] <= offset <= row["end"]
        ]
        if len(hits) != 1:
            return []
        call = hits[0]
        signatures = module_signatures._extract(sources, report["functions"])
        choices = module_completion.alternatives(report, doc, call, signatures)
        span = index.range(call["start"], call["end"])
        remaining = MAX_CANDIDATE_BYTES
        original_size = sum(map(len, sources))
        results = []
        for name, ident in choices:
            size = original_size + len(name.encode()) - (call["end"] - call["start"])
            if size > remaining:
                break
            remaining -= size
            candidates, expected, edits = module_completion.replacement(
                sources, report, call, name, ident, wide=server.project.wide
            )
            by_uri = dict(zip(uris, candidates, strict=True))
            ids = _shifted_ids(snapshot, edits)
            after = server.project.check_candidate(server, snapshot, by_uri)
            require(_stamp(snapshot, server.docs) == stamp)
            if after is None:
                # An ordinary candidate rejection excludes only that option.
                # Authentication failures invalidate the project and prevent
                # the final disk check from publishing any earlier options.
                continue
            require(after.base_revision == snapshot.base_revision)
            require(list(after.sources) == uris and after.sources == by_uri)
            require(modules._same(_inventory(after), expected))
            require(modules._same(after.identities, ids))
            results.append(
                {
                    "label": name,
                    "kind": 3,
                    "detail": ident,
                    "textEdit": {"range": span, "newText": name},
                }
            )
        if results:
            # Use the same final disk reauthentication as closed-file rename,
            # including when the candidate would restore the saved contents.
            require(server.project.authenticate_rename(server, snapshot))
            require(_stamp(snapshot, server.docs) == stamp)
        return results
    except (
        ValueError,
        KeyError,
        TypeError,
        AttributeError,
        IndexError,
        UnicodeError,
        RecursionError,
        OverflowError,
        StopIteration,
        OSError,
    ):
        return []
