"""Checked rename over a manifest, with versions on every edited member."""

import subprocess

import module_rename
import modules
from projection import digest
from wire import compact, require


def _inventory(snapshot):
    projection = snapshot.projection
    require(
        snapshot.status == "verified" and isinstance(projection, modules.Projection)
    )
    require(projection.sources == tuple(digest(s) for s in snapshot.sources.values()))
    require(projection.seal == digest(compact(dict(projection))))
    require(set(projection) == {"functions", "imports", "calls"})
    # This project profile admits direct sites only. Share the group planner
    # without pretending that identity literals are editable references.
    return dict(projection, references=[], indirect=[])


def _stamp(snapshot, docs):
    require(snapshot.agrees(docs))
    result = {}
    for uri in snapshot.sources:
        if uri in docs:
            doc = docs[uri]
            require(type(doc.version) is int and type(doc.epoch) is int)
            result[uri] = (doc.version, doc.epoch, digest(doc.source))
    return result


def _shifted_ids(snapshot, edits):
    """IDs must survive byte-for-byte, shifted only by earlier name edits."""
    expected = []
    for slot, uri in enumerate(snapshot.sources):
        pending = iter((a, b, text) for d, a, b, text in edits if d == slot)
        edit = next(pending, None)
        delta = 0
        for row in snapshot.identities:
            if row["uri"] != uri:
                continue
            start, end = row["start"], row["end"]
            while edit is not None and edit[1] <= start:
                a, b, text = edit
                delta += len(text.encode()) - (b - a)
                edit = next(pending, None)
            require(edit is None or edit[0] >= end)
            expected.append(dict(row, start=start + delta, end=end + delta))
    return expected


class Conflict:
    """Only proven binding conflicts are actionable LSP request failures."""

    def __init__(self, kind, name, key, version, span):
        binding = "function" if kind == "declaration" else "import alias"
        self.message = f"An existing {binding} uses '{name}'. Choose another name or rename that {binding} first."
        self.data = {
            "kind": kind,
            "textDocument": {"uri": key, "version": version},
            "range": span,
        }


def answer(server, snapshot, uri, method, params):
    try:
        require(
            server.fixes
            and method in ("textDocument/prepareRename", "textDocument/rename")
        )
        stamp = _stamp(snapshot, server.docs)
        identifier = params["textDocument"]
        require(identifier["uri"] == uri and uri in stamp)
        if "version" in identifier:
            require(
                type(identifier["version"]) is int
                and identifier["version"] == stamp[uri][0]
            )
        uris = list(snapshot.sources)
        doc = uris.index(uri)
        report = _inventory(snapshot)
        index = snapshot.index(uri, server.encoding)
        hit = module_rename._selection(report, doc, index.offset(params["position"]))
        if hit is None:
            return None
        ident, alias, start, end = hit
        owner = next(f for f in report["functions"] if f["id"] == ident)
        require(owner["name"] != "main")
        old = alias if alias is not None else owner["name"]
        # A distinct alias belongs to one consumer. A provider spelling also
        # binds each import that deliberately uses that same spelling.
        if alias is not None:
            touched = {doc}
        else:
            touched = {owner["doc"]}
            touched.update(
                row["doc"]
                for row in report["imports"]
                if row["target"] == ident and row["name"] == old
            )
        require(server.closed_file_rename or all(uris[d] in stamp for d in touched))
        if server.closed_file_rename:
            require(server.project.authenticate_rename(server, snapshot))
        if method == "textDocument/prepareRename":
            require(_stamp(snapshot, server.docs) == stamp)
            return {"range": index.range(start, end), "placeholder": old}

        try:
            edits = module_rename._plan(
                report,
                ident,
                doc if alias is not None else None,
                alias,
                params["newName"],
            )
        except module_rename.BindingCollision as conflict:
            require(_stamp(snapshot, server.docs) == stamp)
            row = conflict.row
            require(row["doc"] in touched and row["name"] == params["newName"])
            key = uris[row["doc"]]
            a, b = (
                (row["name_start"], row["name_end"])
                if conflict.kind == "declaration"
                else (row["start"], row["end"])
            )
            require(snapshot.sources[key][a:b] == row["name"].encode())
            span = snapshot.index(key, server.encoding).range(a, b)
            if server.closed_file_rename:
                require(server.project.authenticate_rename(server, snapshot))
                require(_stamp(snapshot, server.docs) == stamp)
            return Conflict(
                conflict.kind,
                row["name"],
                key,
                stamp[key][0] if key in stamp else None,
                span,
            )
        require({d for d, _, _, _ in edits} == touched)
        candidates, expected = module_rename._candidate(
            list(snapshot.sources.values()),
            report,
            edits,
            wide_project=server.project.wide,
        )
        by_uri = dict(zip(uris, candidates, strict=True))
        ids = _shifted_ids(snapshot, edits)
        after = server.project.check_candidate(server, snapshot, by_uri)
        require(after is not None and after.base_revision == snapshot.base_revision)
        require(list(after.sources) == uris and after.sources == by_uri)
        require(modules._same(_inventory(after), expected))
        require(modules._same(after.identities, ids))
        require(_stamp(snapshot, server.docs) == stamp)
        if server.closed_file_rename:
            require(server.project.authenticate_rename(server, snapshot))
            require(_stamp(snapshot, server.docs) == stamp)
        changes = []
        for d in sorted(touched):
            key = uris[d]
            index = snapshot.index(key, server.encoding)
            rows = [
                {"range": index.range(a, b), "newText": text}
                for slot, a, b, text in edits
                if slot == d
            ]
            changes.append(
                {
                    "textDocument": {
                        "uri": key,
                        "version": stamp[key][0] if key in stamp else None,
                    },
                    "edits": rows,
                }
            )
        result = {"documentChanges": changes}
        require(len(compact(result)) <= module_rename.LIMIT)
        return result
    except (
        ValueError,
        KeyError,
        TypeError,
        AttributeError,
        RecursionError,
        OverflowError,
        StopIteration,
        OSError,
        subprocess.SubprocessError,
    ):
        return None
