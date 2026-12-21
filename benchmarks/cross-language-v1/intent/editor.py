"""Reproduce the editor lint comparison with trusted local executables."""

import argparse
import json
import os
from pathlib import Path
import re
import select
import subprocess
import sys
import tempfile
import time
from contextlib import contextmanager

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import linting as l  # noqa: E402
import history  # noqa: E402

c = l.c
require = c.require
EDITOR = c.ROOT / "scripts/editor_lsp"
ARCHIVES = {
    **l.HISTORY,
    "linting.json": "1aa0a93e35df8a20f6845acafafe5e88466392ec2ae9530a27f9be12530af8a8",
}


def drivers():
    files = [
        Path(__file__).resolve(),
        HERE / "history.py",
        HERE / "linting.py",
        c.ROOT / "scripts/check_edits/resident.py",
    ]
    files.extend((EDITOR / "lint_support").glob("*.py"))
    return l.drivers() | {p.relative_to(c.ROOT).as_posix(): l.digest(p) for p in files}


def pins(args):
    def git(*options):
        return subprocess.check_output(
            ["git", "-C", args.upstream, *options], timeout=15
        ).strip()

    require(
        args.upstream.is_absolute() and args.scratch.is_absolute(),
        "absolute paths required",
    )
    require(
        git("rev-parse", "HEAD").decode() == l.r.s.UPSTREAM
        and not git("status", "--porcelain"),
        "Intent checkout drift",
    )
    require(
        {name: l.digest(HERE / name) for name in ARCHIVES} == ARCHIVES,
        "prior archive drift",
    )
    return dict(
        upstream=l.r.s.UPSTREAM,
        history=ARCHIVES,
        binaries={
            "compiler": l.digest(args.compiler),
            "intentc": l.digest(args.intentc),
            "python": l.digest(Path(sys.executable)),
        },
        drivers=drivers(),
    )


def packet(data):
    body = json.dumps(data, ensure_ascii=False, separators=(",", ":")).encode()
    return f"Content-Length: {len(body)}\r\n\r\n".encode() + body


def unpack(raw):
    header, sep, body = raw.partition(b"\r\n\r\n")
    require(sep and header == f"Content-Length: {len(body)}".encode(), "bad header")
    return json.loads(body)


class Client:
    def __init__(self, proc, enc):
        self.p = proc
        self.enc = enc
        self.seq = 0
        self.rows = {}
        self.pending = []

    def send(self, method, params, request=False):
        data = dict(jsonrpc="2.0", method=method, params=params)
        if request:
            self.seq += 1
            data["id"] = self.seq
        raw = packet(data)
        require(len(raw) < 4096 and self.p.stdin.write(raw) == len(raw), "short write")
        self.pending.append(raw.decode())

    def read(self, name):
        raw = bytearray()
        deadline = time.monotonic() + 45
        while True:
            header, sep, body = raw.partition(b"\r\n\r\n")
            if sep:
                require(
                    re.fullmatch(rb"Content-Length: [0-9]{1,7}", header),
                    "unexpected LSP header",
                )
                length = int(header.split()[-1])
                require(0 < length <= 1 << 20, "unexpected frame size")
                if len(body) >= length:
                    break
            else:
                require(len(raw) < 4096, "header overflow")
            left = deadline - time.monotonic()
            require(
                left > 0 and select.select([self.p.stdout], [], [], left)[0],
                "LSP deadline",
            )
            chunk = os.read(self.p.stdout.fileno(), 65536)
            require(chunk, "premature EOF")
            raw.extend(chunk)
        raw = bytes(raw)
        msg = unpack(raw)
        require(
            name not in self.rows and msg["jsonrpc"] == "2.0", "unexpected response"
        )
        self.rows[name] = dict(
            requests=self.pending,
            sent=[c.measure(msg.encode(), self.enc) for msg in self.pending],
            wire=raw.decode(),
            cost=c.measure(raw, self.enc),
        )
        self.pending = []
        return msg

    def ask(self, name, method, params):
        self.send(method, params, True)
        msg = self.read(name)
        require(
            msg.get("id") == self.seq and "result" in msg, f"{name}: {str(msg)[:180]}"
        )
        return msg["result"]

    def publication(self, name):
        msg = self.read(name)
        require(
            msg.get("method") == "textDocument/publishDiagnostics",
            "expected publication",
        )
        return msg["params"]["diagnostics"]


@contextmanager
def editor(argv, work, enc):
    with tempfile.TemporaryFile(dir=work) as err:
        proc = subprocess.Popen(
            argv,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=err,
            cwd=work,
            bufsize=0,
            env={"TMPDIR": str(work), "LC_ALL": "C", "PATH": "/usr/bin:/bin"},
        )
        try:
            client = Client(proc, enc)
            yield client
            client.ask("shutdown", "shutdown", None)
            client.send("exit", None)
            proc.stdin.close()
            require(
                proc.wait(timeout=10) == 0
                and not err.tell()
                and not proc.stdout.read(1),
                "unclean shutdown",
            )
        finally:
            if proc.poll() is None:
                proc.kill()
            proc.wait(timeout=10)
            proc.stdin.close()
            proc.stdout.close()


def replay(args, work, enc, mode):
    intent = mode == "intent"
    ext = "intent" if intent else "spx"
    uri = "file:///untouched/lint." + ext
    source = (HERE / ("lint." + ext)).read_text()
    td = dict(uri=uri)
    pull = mode in ("full", "compact", "located", "lint")
    argv = (
        [args.intentc, "lsp"]
        if intent
        else [
            sys.executable,
            "-I",
            "-S",
            "-B",
            EDITOR / "server.py",
            "--compiler",
            args.compiler,
            "--scratch",
            work,
        ]
    )
    if not intent and mode != "default":
        argv.append("--lint-review")
    with editor(argv, work, enc) as client:
        caps = (
            dict(textDocument=dict(diagnostic={}))
            if pull
            else dict(workspace=dict(workspaceEdit=dict(documentChanges=True)))
        )
        init = dict(capabilities=caps)
        if pull:
            init["initializationOptions"] = dict(
                semapraxDiagnosticProfile="full" if mode == "located" else mode
            )
        client.ask("initialize", "initialize", init)
        client.send("initialized", {})
        client.send(
            "textDocument/didOpen",
            dict(
                textDocument=dict(
                    **td,
                    version=1,
                    languageId="intent" if intent else "semaprax",
                    text=source,
                )
            ),
        )

        def change(version, text):
            client.send(
                "textDocument/didChange",
                dict(
                    textDocument=dict(**td, version=version),
                    contentChanges=[dict(text=text)],
                ),
            )

        req = dict(textDocument=dict(**td, version=1))
        if mode in ("located", "lint"):
            client.ask("open", "semaprax/lintLines", req)
            report = client.ask("recovery", "textDocument/diagnostic", req)
        elif pull:
            report = client.ask("open", "textDocument/diagnostic", req)
            client.ask(
                "unchanged",
                "textDocument/diagnostic",
                dict(**req, previousResultId=report["resultId"]),
            )
            client.ask("lines", "semaprax/lintLines", req)
            client.ask("focus", "semaprax/lintReview", dict(**req, code="SPX-LINT005"))
            client.ask("inventory", "semaprax/lintReview", req)
            change(2, source)
            client.ask(
                "identical",
                "textDocument/diagnostic",
                dict(
                    textDocument=dict(**td, version=2),
                    previousResultId=report["resultId"],
                ),
            )
        else:
            client.publication("open")
            change(2, source.replace("used + stuck", "used + missing"))
            client.publication("broken")
            change(3, source)
            client.publication("restored")
            if mode == "checked":
                text = l.REPAIR.decode()
                change(4, text)
                (row,) = client.publication("rename")
                params = dict(
                    textDocument=td,
                    range=row["range"],
                    context=dict(diagnostics=[row], only=["quickfix"]),
                )
                (action,) = client.ask("action", "textDocument/codeAction", params)
                (edit,) = action["edit"]["documentChanges"]
                require(edit["textDocument"] == dict(**td, version=4), "wrong document")
                lines = text.splitlines(keepends=True)
                for item in reversed(edit["edits"]):
                    a, b = (item["range"][part] for part in ("start", "end"))
                    require(
                        a["line"] == b["line"] and item["newText"] == "", "wrong edit"
                    )
                    line = lines[a["line"]]
                    require(
                        line[a["character"] : b["character"]] == "_", "wrong deletion"
                    )
                    lines[a["line"]] = line[: a["character"]] + line[b["character"] :]
                candidate = "".join(lines)
                require(candidate == text.replace("_hint", "hint"), "wrong candidate")
                change(5, candidate)
                client.publication("fixed")

                def delta(name, v):
                    return client.ask(
                        name,
                        "semaprax/lintDelta",
                        dict(textDocument=dict(**td, version=v), previousVersion=v - 1),
                    )

                require(delta("repair_delta", 5)["passed"], "repair rejected")
                require(
                    not client.ask("stale", "textDocument/codeAction", params),
                    "stale edits",
                )
                change(6, text)
                client.publication("before")
                change(7, text.replace("_hint", "_other"))
                client.publication("after")
                require(not delta("regression", 7)["passed"], "undetected regression")
        client.send("textDocument/didClose", dict(textDocument=td))
        if pull:
            client.ask(
                "close",
                "workspace/diagnostic",
                dict(previousResultIds=[dict(uri=uri, value=report["resultId"])]),
            )
        else:
            client.publication("close")
    return client.rows


def run(args):
    before = pins(args)
    enc = c.encoders()
    old = history.replay(args)
    rows = {}
    for mode in ("intent", "default", "checked", "full", "compact", "located", "lint"):
        with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
            rows[mode] = replay(args, Path(dest), enc, mode)
    require(before == pins(args), "driver drift")
    return l.r.s.encode(
        dict(
            schema="semaprax.intent-editor.v1", tools=before, history=old, sessions=rows
        )
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in (
        "compiler",
        "intentc",
        "upstream",
        "scratch",
        "frontend",
        "thera",
        "verify",
    ):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    options = parser.parse_args()
    output = run(options)
    if options.verify:
        require(output == c.read(options.verify, 1 << 20), "archive mismatch")
    sys.stdout.buffer.write(output)
