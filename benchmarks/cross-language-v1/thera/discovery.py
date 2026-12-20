"""Replay the closed-project editor and resident change experiments."""

import argparse
import os
from pathlib import Path
import select
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
import workspace
import patches
from workspace import live, c, review, encode, require, read, message, resident, unpack

PRIOR = "sha256:023a3880bd66698368737d20576a4a31a7c6f1ed0ea7e950b3b5e6f03ab1fdd3"


def fixtures(prior, spx):
    if not spx:
        return {k: v.encode() for k, v in prior["thera_references"]["files"].items()}
    files = resident._sources()
    files["semaprax.toml"] = files["semaprax.toml"].replace(
        b'"src/tests.spx"]', b'"src/extra.spx", "src/tests.spx"]'
    )
    files["src/extra.spx"] = (
        b'module calculator.extra;\n\n@id("other.add")\nfn add() -> i64\n{\n    7\n}\n'
    )
    return files


class Editor:
    def __init__(self, argv, work):
        self.p = subprocess.Popen(
            argv,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            bufsize=0,
            cwd=work,
            env={"TMPDIR": str(work), "LC_ALL": "C", "PATH": "/usr/bin:/bin"},
        )
        self.seq = 0
        self.buffer = b""

    def send(self, method, params, mid=None):
        data = message(method, params, mid)
        require(
            len(data) < 4096 and self.p.stdin.write(data) == len(data),
            "LSP input failure",
        )

    def ask(self, method, params, code=None):
        self.seq += 1
        self.send(method, params, self.seq)
        deadline = time.monotonic() + 40
        while True:
            header, sep, body = self.buffer.partition(b"\r\n\r\n")
            if sep and len(body) >= int(header.removeprefix(b"Content-Length: ")):
                result, self.buffer, _ = unpack(self.buffer)
                require(
                    result["id"] == self.seq and result["jsonrpc"] == "2.0",
                    "unexpected response",
                )
                if code is not None:
                    require(result["error"]["code"] == code, "unexpected refusal")
                    return code
                return result["result"]
            remaining = deadline - time.monotonic()
            require(
                len(self.buffer) < 65536
                and remaining > 0
                and select.select([self.p.stdout], [], [], remaining)[0],
                "LSP deadline",
            )
            data = os.read(self.p.stdout.fileno(), 65536)
            require(data, "truncated reply")
            self.buffer += data

    def close(self):
        try:
            require(self.ask("shutdown", None) is None, "shutdown")
            self.send("exit", None)
            require(
                self.p.wait(timeout=10) == 0
                and not self.buffer
                and not self.p.stdout.read(1)
                and not self.p.stderr.read(1),
                "unexpected terminal output",
            )
        finally:
            self.abort()

    def abort(self):
        if self.p.poll() is None:
            self.p.kill()
        self.p.wait(timeout=10)
        for fd in [self.p.stdin, self.p.stdout, self.p.stderr]:
            fd.close()


def probe(work, tools, prior, spx):
    files = fixtures(prior, spx)
    for name, data in files.items():
        path = work / name
        path.parent.mkdir(exist_ok=True)
        path.write_bytes(data)
    paths = {(work / name).as_uri(): name for name in files}
    provider = "src/core.spx" if spx else "core.thera"
    consumer = "src/app.spx" if spx else "app.thera"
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
        ]
        if spx
        else [tools["runtime"], tools["frontend"], "lsp"]
    )
    client = Editor(argv, work)

    def loc(row):
        path = paths[row["uri"]]
        start, end = row["range"]["start"], row["range"]["end"]
        line = files[path].splitlines()[start["line"]]
        require(
            start["line"] == end["line"]
            and line[start["character"] : end["character"]] == b"add",
            "name span",
        )
        return [path, start["line"], start["character"]]

    try:
        caps = client.ask(
            "initialize",
            dict(
                processId=None,
                rootUri=work.as_uri(),
                workspaceFolders=[dict(uri=work.as_uri(), name="comparison")],
                capabilities=dict(textDocument=dict(diagnostic={})),
            ),
        )["capabilities"]
        client.send("initialized", {})
        key = {"uri": (work / provider).as_uri()}
        source = files[provider].decode()
        client.send(
            "textDocument/didOpen",
            dict(
                textDocument=dict(
                    key,
                    languageId="semaprax" if spx else "thera",
                    version=1,
                    text=source,
                )
            ),
        )
        position = dict(line=3 if spx else 0, character=4 if spx else 8)
        point = dict(textDocument=key, position=position)
        symbols = sorted(
            loc(x["location"])
            for x in client.ask("workspace/symbol", dict(query="add"))
            if x["name"] == "add"
        )

        def references():
            # Resolve returned positions against the original text so a stale
            # result can be recorded even while the call is absent on disk.
            return sorted(
                loc(x)
                for x in client.ask(
                    "textDocument/references",
                    dict(point, context=dict(includeDeclaration=False)),
                )
            )

        refs = references()
        path = work / consumer
        original = files[consumer]
        changed = (
            original.replace(b"add(multiply", b"subtract(multiply")
            if spx
            else original.replace(b"core.add(1, 2)", b"1")
        )
        require(
            changed != original and read(path, 4096) == original, "closed edit fixture"
        )

        def notify():
            client.send(
                "workspace/didChangeWatchedFiles",
                dict(changes=[dict(uri=path.as_uri(), type=2)]),
            )

        path.write_bytes(changed)
        missed = references()
        notify()
        delivered = references()
        require(read(path, 4096) == changed, "client changed closed input")
        path.write_bytes(original)
        notify()
        restored = references()
        watcher = dict(
            digest=c.digest(changed),
            missed=missed,
            delivered=delivered,
            restored=restored,
        )
        hierarchy = client.ask(
            "textDocument/prepareCallHierarchy", point, None if spx else -32601
        )
        if spx:
            (item,) = hierarchy
            require(item["data"]["id"] == "calculator.add", "wrong provider")

            def incoming():
                return sorted(
                    loc(dict(uri=edge["from"]["uri"], range=r))
                    for edge in client.ask(
                        "callHierarchy/incomingCalls", dict(item=item)
                    )
                    for r in edge["fromRanges"]
                )

            hierarchy = incoming()
            require(hierarchy == refs, "wrong incoming calls")

        def diagnose():
            row = client.ask(
                "textDocument/diagnostic",
                dict(textDocument=dict(uri=(work / consumer).as_uri())),
            )
            require(row["kind"] == "full", "diagnostic shape")
            return [d["message"] for d in row["items"]]

        results = [diagnose()]
        broken = (
            source.replace("calculator.add", "calculator.sum")
            if spx
            else source.replace("fn add", "fn sum")
        )
        for version, text in enumerate((broken, source), 2):
            client.send(
                "textDocument/didChange",
                dict(
                    textDocument=dict(key, version=version),
                    contentChanges=[dict(text=text)],
                ),
            )
            results.append(diagnose())
            if spx:
                require(incoming() == [], "accepted stale item")
        other = "src/extra.spx" if spx else "unrelated.thera"
        client.send(
            "textDocument/didOpen",
            dict(
                textDocument=dict(
                    uri=(work / other).as_uri(),
                    languageId="semaprax" if spx else "thera",
                    version=1,
                    text=files[other].decode(),
                )
            ),
        )
        both = sorted(
            loc(x["location"])
            for x in client.ask("workspace/symbol", dict(query="add"))
            if x["name"] == "add"
        )
        client.close()
    finally:
        client.abort()
    for name, data in files.items():
        require(read(work / name, 4096) == data, "editor wrote input")
        (work / name).unlink()
    if spx:
        (work / "src").rmdir()
    require(not list(work.iterdir()), "unexpected editor artifacts")
    return dict(
        sources={p: c.digest(v) for p, v in files.items()},
        symbols=symbols,
        open_symbols=both,
        watcher=watcher,
        references=refs,
        call_hierarchy=hierarchy,
        advertised=bool(caps.get("callHierarchyProvider")),
        consumer=results,
    )


def verify(results, prior):
    for name, spx in (("semaprax", True), ("thera", False)):
        trace = results[name]
        data = fixtures(prior, spx)
        require(
            {k: c.digest(v) for k, v in data.items()} == trace["sources"],
            "fixture drift",
        )
        require(trace["advertised"] == spx, "capability change")
        refs = trace["references"]
        watcher = trace["watcher"]
        changed = (
            data["src/app.spx"].replace(b"add(multiply", b"subtract(multiply")
            if spx
            else data["app.thera"].replace(b"core.add(1, 2)", b"1")
        )
        require(watcher["digest"] == c.digest(changed), "closed source digest drift")
        require(
            watcher["restored"] == refs and watcher["delivered"] == refs[1:],
            "watcher recovery drift",
        )
        require(
            watcher["missed"] == (refs[1:] if spx else refs),
            f"missed-event behavior changed {watcher}",
        )
        require(
            [r[0] for r in refs]
            == (
                ["src/app.spx", "src/tests.spx"]
                if spx
                else ["app.thera", "other.thera"]
            ),
            "closed caller mismatch",
        )
        require(trace["call_hierarchy"] == (refs if spx else -32601), "hierarchy drift")
        for path, line, col in refs + trace["symbols"] + trace["open_symbols"]:
            require(
                data[path].splitlines()[line][col : col + 3] == b"add",
                "wrong reference",
            )
        require(
            [x[0] for x in trace["symbols"]]
            == (["src/core.spx", "src/extra.spx"] if spx else ["core.thera"]),
            f"symbol scope changed: {trace['symbols']}",
        )
        require(
            [x[0] for x in trace["open_symbols"]]
            == (
                ["src/core.spx", "src/extra.spx"]
                if spx
                else ["core.thera", "unrelated.thera"]
            ),
            "open symbol mismatch",
        )
        before, broken, after = trace["consumer"]
        require(
            not before and broken and not after,
            f"consumer diagnostic drift: {trace['consumer']}",
        )


def run(args):
    prior_bytes = read(c.HERE / "workspace.json", 1 << 20)
    require(c.digest(prior_bytes) == PRIOR, "eighth receipt drift")
    prior = live.check.parse_json(prior_bytes.decode())
    tools = {
        "compiler": args.compiler,
        "runtime": args.thera / "runtime/target/release/thera-rt",
        "frontend": args.frontend,
    }

    def pins():
        return {
            str(p.relative_to(c.ROOT)): review._file_digest(p)
            for p in (Path(__file__), Path(patches.__file__))
        }

    scripts = pins()
    replay = workspace.run(args)
    require(
        (prior | {"tools": replay["tools"]}) == replay, "previous observations changed"
    )
    result = dict(
        schema="semaprax.thera.discovery.v1",
        thera_revision=c.THERA,
        baseline=PRIOR,
        drivers=scripts,
        tools=replay["tools"],
        replay=c.digest(encode(replay)),
    )
    enc = c.encoders()
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        work = Path(dest)
        result["editors"] = {
            key: probe(work, tools, prior, key == "semaprax")
            for key in ["thera", "semaprax"]
        }
        verify(result["editors"], prior)
        result["ranges"] = patches.run(work, tools, enc)
        require(
            not list(work.iterdir()) and pins() == scripts,
            "unexpected files or driver drift",
        )
    live.inventory(args.thera, args.frontend)
    for key, path in tools.items():
        require(review._file_digest(path) == result["tools"][key], "tool drift")
    for path, sha in replay["tools"]["drivers"].items():
        require(review._file_digest(c.ROOT / path) == sha, "adapter drift")
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "thera", "frontend", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    args = parser.parse_args()
    try:
        report = encode(run(args))
        if args.verify:
            require(report == read(args.verify, 1 << 20), "receipt drift")
        sys.stdout.buffer.write(report)
    except (
        ValueError,
        TypeError,
        OSError,
        KeyError,
        IndexError,
        subprocess.SubprocessError,
    ) as err:
        sys.exit(f"discovery comparison refused: {err}")
