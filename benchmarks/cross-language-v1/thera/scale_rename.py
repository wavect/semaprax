"""Replay a provider rename and collision in both pinned LSP implementations."""

from pathlib import Path
import os
import select
import time
import re
import sys
import tempfile

import discovery as d
from discovery import c, read, require

REPLACEMENT = "increase"


def _fixture(spx):
    raw = read(c.HERE / "workspace.json", 1 << 20)
    require(c.digest(raw) == d.PRIOR, "rename fixture archive drift")
    files = d.fixtures(d.live.check.parse_json(raw.decode()), spx)
    if spx:
        order = ["src/core.spx", "src/app.spx", "src/tests.spx"]
    else:
        order = ["core.thera", "app.thera", "other.thera"]
        # The calculator already declares subtract. Give the Thera provider
        # the same collision without changing any of its existing call sites.
        files[order[0]] += (
            b"pub fn subtract(left: Int, right: Int) -> Int { return left - right; }\n"
        )
    return files, {name: 7 + i for i, name in enumerate(order)}


def _sites(source, name):
    """These ASCII fixtures distinguish editable names from persistent IDs."""
    pattern = rb"\b" + name.encode() + rb"(?=[(;])"
    return [
        [line, m.start(), m.end()]
        for line, text in enumerate(source.splitlines())
        for m in re.finditer(pattern, text)
    ]


def _span(row):
    start, end = row["range"]["start"], row["range"]["end"]
    require(start["line"] == end["line"], "multiline rename")
    span = [start["line"], start["character"], end["character"]]
    require(all(type(x) is int and x >= 0 for x in span), "invalid position")
    return span


def _plan(edit, paths, versions, spx):
    require(
        set(edit) == ({"documentChanges"} if spx else {"changes"}),
        "unexpected workspace edit",
    )
    if spx:
        rows = edit["documentChanges"]
    else:
        rows = [
            {"textDocument": {"uri": uri, "version": None}, "edits": edits}
            for uri, edits in edit["changes"].items()
        ]
    selected = {}
    for row in rows:
        key = row["textDocument"]
        name = paths[key["uri"]]
        require(name in versions and name not in selected, "unexpected edited file")
        require(
            (type(key["version"]) is int and key["version"] == versions[name])
            if spx
            else key["version"] is None,
            "version drift",
        )
        require(
            all(
                set(e) == {"range", "newText"} and e["newText"] == REPLACEMENT
                for e in row["edits"]
            ),
            "unexpected replacement",
        )
        selected[name] = {
            "version": key["version"],
            "spans": sorted(_span(e) for e in row["edits"]),
        }
    require(selected.keys() == versions.keys(), "missing edits")
    return selected


def _replay(source, spans):
    require(spans == _sites(source, "add"), "wrong provider sites")
    lines = source.splitlines(keepends=True)
    for line, start, end in reversed(spans):
        require(lines[line][start:end] == b"add", "stale edit")
        lines[line] = lines[line][:start] + REPLACEMENT.encode() + lines[line][end:]
    return b"".join(lines)


def _expected_conflict(files, versions, spx):
    expected = {"code": -32803}
    if spx:
        provider = next(iter(versions))
        (span,) = _sites(files[provider], "subtract")
        expected.update(
            kind="declaration", path=provider, version=versions[provider], span=span
        )
    return expected


def _conflict(client, point, paths, files, versions, spx):
    # The earlier driver returns only the numeric error. Inspect its complete
    # frame here so we can replay the reported location against original bytes.
    client.seq += 1
    client.send("textDocument/rename", dict(point, newName="subtract"), client.seq)
    deadline = time.monotonic() + 40
    while True:
        header, sep, body = client.buffer.partition(b"\r\n\r\n")
        if sep and len(body) >= int(header.removeprefix(b"Content-Length: ")):
            reply, client.buffer, _ = d.unpack(client.buffer)
            break
        wait = deadline - time.monotonic()
        require(
            len(client.buffer) < 65536
            and wait > 0
            and select.select([client.p.stdout], [], [], wait)[0],
            "collision deadline",
        )
        data = os.read(client.p.stdout.fileno(), 65536)
        require(data, "truncated collision")
        client.buffer += data
    require(
        set(reply) == {"jsonrpc", "id", "error"}
        and reply["jsonrpc"] == "2.0"
        and reply["id"] == client.seq,
        "rename allowed",
    )
    error = reply["error"]
    require("subtract" in error["message"], "unnamed collision")
    result = {"code": error["code"]}
    if spx:
        proof = error["data"]
        doc = proof["textDocument"]
        result.update(
            kind=proof["kind"],
            path=paths[doc["uri"]],
            version=doc["version"],
            span=_span(proof),
        )
    require(
        result == _expected_conflict(files, versions, spx), "invalid conflict evidence"
    )
    return result


def _probe(tools, work, spx):
    files, versions = _fixture(spx)
    provider = next(iter(versions))
    for name, data in files.items():
        path = work / name
        path.parent.mkdir(exist_ok=True)
        path.write_bytes(data)
    paths = {(work / name).as_uri(): name for name in files}
    argv = (
        [
            sys.executable,
            "-I",
            "-S",
            "-B",
            c.ROOT / "scripts/editor_lsp/server.py",
            "--compiler",
            tools["compiler"],
            "--scratch",
            work,
            "--project",
            work / "semaprax.toml",
            "--project-session",
        ]
        if spx
        else [tools["runtime"], tools["frontend"], "lsp"]
    )
    client = d.Editor(argv, work)
    try:
        caps = client.ask(
            "initialize",
            dict(
                processId=None,
                rootUri=work.as_uri(),
                workspaceFolders=[dict(uri=work.as_uri(), name="comparison")],
                capabilities=dict(
                    textDocument=dict(diagnostic={}, rename=dict(prepareSupport=True)),
                    workspace=dict(workspaceEdit=dict(documentChanges=True)),
                ),
            ),
        )["capabilities"]
        require(caps["renameProvider"], "rename unavailable")
        client.send("initialized", {})
        for name, version in versions.items():
            client.send(
                "textDocument/didOpen",
                dict(
                    textDocument=dict(
                        uri=(work / name).as_uri(),
                        languageId="semaprax" if spx else "thera",
                        version=version,
                        text=files[name].decode(),
                    )
                ),
            )
        point = dict(
            textDocument=dict(uri=(work / provider).as_uri()),
            position=dict(line=3 if spx else 0, character=4 if spx else 8),
        )
        method = "textDocument/rename"
        collision = _conflict(client, point, paths, files, versions, spx)
        edit = client.ask(method, dict(point, newName=REPLACEMENT))
        selected = _plan(edit, paths, versions, spx)
        candidates = {}
        for name, version in versions.items():
            candidate = _replay(files[name], selected[name]["spans"])
            selected[name]["candidate"] = c.digest(candidate)
            candidates[name] = candidate
            client.send(
                "textDocument/didChange",
                dict(
                    textDocument=dict(uri=(work / name).as_uri(), version=version + 1),
                    contentChanges=[dict(text=candidate.decode())],
                ),
            )
        refs = client.ask(
            "textDocument/references",
            dict(point, context=dict(includeDeclaration=False)),
        )
        calls = sorted([[paths[r["uri"]], *_span(r)] for r in refs])
        require(
            calls
            == sorted(
                [
                    [name, *_sites(data, REPLACEMENT)[-1]]
                    for name, data in candidates.items()
                    if name != provider
                ]
            ),
            "replayed references changed",
        )
        errors = {}
        for name in versions:
            report = client.ask(
                "textDocument/diagnostic",
                dict(textDocument=dict(uri=(work / name).as_uri())),
            )
            require(report["kind"] == "full", "diagnostic shape")
            errors[name] = sum(item.get("severity", 1) == 1 for item in report["items"])
            require(errors[name] == 0, "replay diagnostic error")
        client.close()
    finally:
        client.abort()
    for name, data in files.items():
        require(read(work / name, 4096) == data, "language server changed source")
        (work / name).unlink()
    if spx:
        (work / "src").rmdir()
    require(not list(work.iterdir()), "unexpected editor artifacts")
    return dict(
        sources={name: c.digest(data) for name, data in files.items()},
        collision=collision,
        versioned=spx,
        edits=selected,
        replayed_calls=calls,
        errors=errors,
    )


def probe(tools, work):
    result = {}
    for label in ("thera", "semaprax"):
        with tempfile.TemporaryDirectory(dir=work) as root:
            result[label] = _probe(tools, Path(root), label == "semaprax")
    return result


def check(testcase, report):
    testcase.assertEqual(set(report), {"thera", "semaprax"})
    for label, data in report.items():
        spx = label == "semaprax"
        files, versions = _fixture(spx)
        testcase.assertEqual(
            data["sources"], {name: c.digest(blob) for name, blob in files.items()}
        )
        testcase.assertEqual(
            data["collision"], _expected_conflict(files, versions, spx)
        )
        testcase.assertIs(data["versioned"], spx)
        testcase.assertEqual(data["errors"], dict.fromkeys(versions, 0))
        testcase.assertEqual(set(data["edits"]), set(versions))
        calls = []
        for name, version in versions.items():
            spans = _sites(files[name], "add")
            blob = _replay(files[name], spans)
            testcase.assertEqual(
                data["edits"][name],
                dict(
                    version=version if spx else None,
                    spans=spans,
                    candidate=c.digest(blob),
                ),
            )
            if name != next(iter(versions)):
                calls.append([name, *_sites(blob, REPLACEMENT)[-1]])
        testcase.assertEqual(data["replayed_calls"], sorted(calls))
        testcase.assertEqual(
            sum(len(x["spans"]) for x in data["edits"].values()), 5 if spx else 3
        )
