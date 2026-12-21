"""Recheck one direct callee replacement at a time against the whole project."""

import module_completion
import module_signatures
import modules
from project_rename import _inventory, _shifted_ids, _stamp
from wire import require

# Preserve the ordinary 16 x 256 KiB work budget for --project-wide too.
MAX_CANDIDATE_BYTES = 4 << 20


def _prefix(source, offset):
    """Require the end of one identifier token before the existing argument list."""
    tokens = module_signatures._tokens(source)
    for i, (token, start, end) in enumerate(tokens):
        if end == offset:
            name = token.decode("ascii")
            require(name.isidentifier())
            require(i + 1 < len(tokens) and tokens[i + 1][0] == b"(")
            return name, start
    raise ValueError("missing callee prefix")


def complete_prefix(server, snapshot, uri, offset, stamp):
    """The saved inventory supplies spellings. Only checked trials supply results."""
    index = snapshot.index(uri, server.encoding)
    doc = list(snapshot.sources).index(uri)
    prefix, start = _prefix(snapshot.sources[uri], offset)
    base = server.project.repair_base(snapshot)
    visible = module_completion.visible_names(_inventory(base), doc)
    require(all(name != prefix for name, _ in visible))
    choices = [(name, ident) for name, ident in visible if name.startswith(prefix)]
    require(len({name for name, _ in choices}) == len(choices))
    span = index.range(start, offset)
    remaining = MAX_CANDIDATE_BYTES
    size = sum(map(len, snapshot.sources.values()))
    results = []
    for name, target in choices[: module_completion.MAX_REVIEWS]:
        suffix = name[len(prefix) :]
        remaining -= size + len(suffix.encode())
        if remaining < 0:
            break
        trial = server.project.check_insertion(server, snapshot, uri, offset, suffix)
        require(_stamp(snapshot, server.docs) == stamp)
        if trial is None:
            continue
        # A successful parse alone could describe a declaration, or the
        # same alias could have changed targets in an unsaved overlay.
        calls = [
            row
            for row in _inventory(trial)["calls"]
            if row["doc"] == doc and row["start"] == start
        ]
        require(len(calls) == 1)
        call = calls[0]
        require(
            call["name"] == name
            and call["target"] == target
            and call["end"] == offset + len(suffix.encode())
        )
        results.append(
            {
                "label": name,
                "kind": 3,
                "detail": target,
                "textEdit": {"range": span, "newText": name},
            }
        )
    if results:
        require(server.project.authenticate_rename(server, snapshot))
        require(_stamp(snapshot, server.docs) == stamp)
    return results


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
