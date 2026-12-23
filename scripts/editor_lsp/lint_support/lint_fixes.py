"""Versioned lint quick fixes derived solely from fresh compiler evidence."""

import re
import subprocess
import tempfile
from pathlib import Path

import actions
from positions import Index, MAX_SOURCE
import projection
from wire import decode, require

_DISCARD = "SPX-LINT001"
_RENAME = "SPX-LINT002"
_UNUSED = "SPX-LINT003"
# Always manual, but counted by the compiler plan.
_FLOW = "SPX-LINT010"
_COPY = "SPX-LINT011"
_VACUOUS = "SPX-LINT012"
_INPUT = "SPX-LINT013"
_UNREAD = "SPX-LINT014"
_LOGIC = {f"SPX-LINT{i:03}" for i in range(15, 22)}
_REPAIRABLE = {_DISCARD, _RENAME, _UNUSED, _FLOW, _COPY, _VACUOUS, _INPUT, _UNREAD} | _LOGIC
_DIGEST = re.compile(r"sha256:[0-9a-f]{64}")


def _key(row):
    return row["code"], *row["data"]["span"]


def _selection(source, encoding, pub, params, index):
    current = pub["params"]
    version = current["version"]
    identifier = params["textDocument"]
    uri = identifier["uri"]
    projection.brief(pub, uri, version, source, encoding)
    if "version" in identifier:
        require(type(identifier["version"]) is int and identifier["version"] == version)
    context = params["context"]
    only = context.get("only", ["quickfix"])
    require(
        type(only) is list
        and all(type(x) is str for x in only)
        and any(x in ("", "quickfix") for x in only)
    )
    area = params["range"]
    require(type(area) is dict and set(area) == {"start", "end"})
    start, end = index.offset(area["start"]), index.offset(area["end"])
    require(start <= end)

    selected = context["diagnostics"]
    require(type(selected) is list and 1 <= len(selected) <= 64)
    # Check scalar types before comparing echoed JSON (True == 1 in Python).
    projection.brief(
        {**pub, "params": {**current, "diagnostics": selected}},
        uri,
        version,
        source,
        encoding,
    )
    published = current["diagnostics"]
    require(all(row["severity"] == 2 for row in published))
    available = {_key(row): row for row in published if row["code"] in _REPAIRABLE}
    require(len(available) <= 64)
    keys = set()
    for row in selected:
        require(type(row["data"]["lintEpoch"]) is int)
        key = _key(row)
        require(key not in keys and available.get(key) == row)
        require(actions._intersects(start, end, *key[1:]))
        keys.add(key)
    if any(code == _RENAME for code, _, _ in keys):
        require(len(keys) == 1)
        mode = "rename"
    else:
        mode = "fix"
    return mode, sorted(keys, key=lambda k: k[1:]), available


def _expected(source, mode, keys):
    """Derive the only admissible edits from selected diagnostic ranges."""
    if mode == "rename":
        _, a, b = keys[0]
        name = source[a:b]
        require(re.fullmatch(rb"_[a-zA-Z][a-zA-Z0-9_]*", name))
        # The checked profile refuses unaccounted occurrences, including in
        # comments. Every occurrence must have exactly one leading deletion.
        require(2 <= source.count(name) <= 64)
        return [
            (_RENAME, m.start(), m.start() + 1, "")
            for m in re.finditer(re.escape(name), source)
        ]
    result = []
    for code, a, b in keys:
        require(a < b)
        if code == _UNUSED:
            require(not source[a:b].startswith(b"_"))
            result.append((code, a, a, "_"))
        else:
            require(code == _DISCARD)
            start = source.rfind(b"\n", 0, a) + 1
            end = source.find(b"\n", b) + 1 or len(source)
            require(not source[start:a].strip(b" \t"))
            suffix = source[b:end].removesuffix(b"\n").removesuffix(b"\r")
            require(suffix.strip(b" \t") == b";")
            require(
                not any(
                    marker in source[a:b] for marker in (b"\r", b"\n", b"//", b"/*")
                )
            )
            result.append((code, start, end, ""))
    return result


def _checked_edits(plan, mode, source, keys, available, index):
    expected = _expected(source, mode, keys)
    fields = {"schema", "source", "revision", "edits", "candidate", "status"}
    if mode == "fix":
        fields.update(("total", "manual"))
        fields.update({"accepted"} & plan.keys())
    require(type(plan) is dict and set(plan) == fields)
    require(plan["schema"] == f"semaprax.lint-{mode}.v1" and plan["status"] == "ready")
    require(
        plan["source"] == projection.digest(source)
        and _DIGEST.fullmatch(plan["revision"])
    )
    candidate = plan["candidate"]
    require(
        type(candidate) is dict
        and set(candidate) == {"revision", "remaining", "source"}
    )
    require(
        _DIGEST.fullmatch(candidate["revision"])
        and type(candidate["remaining"]) is int
        and candidate["remaining"] == len(available) - len(keys)
    )
    edits = plan["edits"]
    require(type(edits) is list and len(edits) == len(expected))
    if mode == "fix":
        require(type(plan["total"]) is int and plan["total"] == len(available))
        manual = plan["manual"]
        rest = set(available).difference(keys)
        require(type(manual) is list and len(manual) == len(rest))
        for row in manual:
            require(
                type(row) is dict
                and set(row) == {"code", "line", "start", "end", "reason"}
            )
            a, b = row["start"], row["end"]
            require(
                type(a) is int
                and type(b) is int
                and type(row["line"]) is int
                and row["line"] == 1 + source.count(b"\n", 0, a)
                and type(row["reason"]) is str
                and row["reason"]
            )
            rest.remove((row["code"], a, b))
    pieces, converted = [], []
    cursor, last = 0, -1
    for edit, (code, a, b, text) in zip(edits, expected, strict=True):
        require(
            type(edit) is dict
            and set(edit) == {"code", "line", "start", "end", "replacement"}
        )
        require(all(type(edit[k]) is int for k in ("line", "start", "end")))
        require(
            (edit["code"], edit["start"], edit["end"], edit["replacement"])
            == (code, a, b, text)
        )
        require(
            last < a
            and cursor <= a <= b <= len(source)
            and edit["line"] == 1 + source.count(b"\n", 0, a)
        )
        pieces.extend((source[cursor:a], text.encode()))
        converted.append(dict(range=index.range(a, b), newText=text))
        cursor, last = b, a
    pieces.append(source[cursor:])
    result = b"".join(pieces)
    require(
        len(result) <= MAX_SOURCE and candidate["source"] == projection.digest(result)
    )
    return converted, result


def offer(compiler, scratch, source, encoding, publication, params):
    """Regenerate the entire checked edit or offer nothing."""
    try:
        index = Index(source, encoding)
        mode, keys, available = _selection(source, encoding, publication, params, index)
        actions._resident.regular(compiler)
        require(scratch.is_absolute() and scratch.is_dir())
        with tempfile.TemporaryDirectory(dir=scratch) as root:
            work = Path(root)
            path = work / "probe.spx"
            path.write_bytes(source)

            def run(flag, argument):
                status, raw = actions._resident.invoke(
                    [
                        str(compiler),
                        "check",
                        path.name,
                        "--lint",
                        f"--{mode}-{flag}",
                        argument,
                    ],
                    b"",
                    work,
                    MAX_SOURCE,
                )
                require(status == 0 and path.read_bytes() == source)
                return raw

            raw = run("plan", "--json")
            require(raw.endswith(b"\n") and raw.count(b"\n") == 1)
            edits, candidate = _checked_edits(
                decode(raw), mode, source, keys, available, index
            )
            require(run("preview", projection.digest(source)) == candidate)
        current = publication["params"]
        change = dict(
            textDocument=dict(uri=current["uri"], version=current["version"]),
            edits=edits,
        )
        title = (
            "Rename checked underscore local"
            if mode == "rename"
            else "Apply checked lint fixes"
        )
        return [
            dict(
                title=title,
                kind="quickfix",
                diagnostics=[available[k] for k in keys],
                edit=dict(documentChanges=[change]),
            )
        ]
    except (
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        OSError,
        RecursionError,
        OverflowError,
        subprocess.SubprocessError,
    ):
        return []
