"""Opt-in end-to-end editor protocol test against the real compiler."""

import json
import os
from pathlib import Path
import selectors
import subprocess
import sys
import tempfile
import time
import unittest

sys.path.insert(0, str(Path(__file__).parent))
import positions
import projection
import wire

SERVER = Path(__file__).with_name("server.py").resolve()
SOURCE = b'module probe;\n@id("app.main") fn main() -> i64 { 1i64 }\n'


class Client:
    def __init__(self, compiler, scratch, *, project=None, project_flags=()):
        self.proc = subprocess.Popen(
            [
                sys.executable,
                "-I",
                "-B",
                str(SERVER),
                "--compiler",
                str(compiler),
                "--scratch",
                str(scratch),
                *(["--project", str(project)] if project else []),
                *project_flags,
            ],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            bufsize=0,
        )
        self.buffer = bytearray()

    def send(self, method, params=None, ident=None):
        message = {"jsonrpc": "2.0", "method": method}
        if params is not None:
            message["params"] = params
        if ident is not None:
            message["id"] = ident
        self.proc.stdin.write(wire.frame(message))
        self.proc.stdin.flush()

    def receive(self):
        deadline = time.monotonic() + 45
        with selectors.DefaultSelector() as selector:
            selector.register(self.proc.stdout, selectors.EVENT_READ)
            while True:
                marker = self.buffer.find(b"\r\n\r\n")
                if marker >= 0:
                    header = bytes(self.buffer[:marker])
                    if not header.startswith(b"Content-Length: ") or b"\r\n" in header:
                        raise AssertionError("invalid server frame header")
                    length = int(header[len(b"Content-Length: ") :])
                    if not 0 < length <= wire.MAX_BODY:
                        raise AssertionError("invalid server frame length")
                    end = marker + 4 + length
                    if len(self.buffer) >= end:
                        body = bytes(self.buffer[marker + 4 : end])
                        del self.buffer[:end]
                        return json.loads(body)
                elif len(self.buffer) > wire.MAX_HEADER:
                    raise AssertionError("oversized server frame header")
                remaining = deadline - time.monotonic()
                if remaining <= 0 or not selector.select(remaining):
                    raise AssertionError("server response timeout")
                data = os.read(self.proc.stdout.fileno(), 65536)
                if not data:
                    raise AssertionError("server closed stdout")
                self.buffer.extend(data)

    def expect_clear(self, uri):
        packet = self.receive()
        if packet != dict(
            jsonrpc="2.0",
            method="textDocument/publishDiagnostics",
            params=dict(uri=uri, diagnostics=[]),
        ):
            raise AssertionError(f"expected unversioned clear for {uri}, got {packet}")

    def close(self):
        if self.proc.poll() is None:
            self.proc.kill()
        self.proc.wait(timeout=10)
        for stream in (self.proc.stdin, self.proc.stdout, self.proc.stderr):
            stream.close()


def action_params(uri, diagnostic):
    return {
        "textDocument": {"uri": uri},
        "range": diagnostic["range"],
        "context": {"diagnostics": [diagnostic], "only": ["quickfix"]},
    }


@unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
class LiveTests(unittest.TestCase):
    def test_live_protocol(self):
        compiler = Path(os.environ["SPX"]).resolve()
        with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR")) as root:
            root = Path(root)
            scratch = root / "scratch"
            scratch.mkdir()
            uri1 = (root / "unsaved-one.spx").as_uri()
            uri2 = (root / "unsaved-two.spx").as_uri()
            for encoding in ("utf-16", "utf-8", "utf-32"):
                with self.subTest(encoding=encoding):
                    client = Client(compiler, scratch)
                    try:
                        self.exercise(client, compiler, scratch, uri1, uri2, encoding)
                    finally:
                        client.close()
                    self.assertFalse((root / "unsaved-one.spx").exists())
                    self.assertFalse((root / "unsaved-two.spx").exists())

    def exercise(self, client, compiler, scratch, uri1, uri2, encoding):
        client.send(
            "initialize",
            {
                "capabilities": {
                    "general": {"positionEncodings": [encoding]},
                    "workspace": {"workspaceEdit": {"documentChanges": True}},
                }
            },
            1,
        )
        init = client.receive()
        self.assertEqual(init["id"], 1)
        self.assertEqual(init["result"]["capabilities"]["positionEncoding"], encoding)
        client.send("initialized", {})

        def check_publication(uri, version, source):
            publication = client.receive()
            self.assertEqual(publication["params"]["uri"], uri)
            self.assertEqual(publication["params"]["version"], version)
            brief = subprocess.run(
                [str(compiler), "check", "--brief-json"],
                input=source,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                cwd=scratch,
                timeout=30,
            )
            self.assertIn(brief.returncode, (0, 1))
            self.assertEqual(
                projection.brief(publication, uri, version, source, encoding),
                brief.stdout,
            )
            return publication

        def open_doc(uri, version, source):
            client.send(
                "textDocument/didOpen",
                {
                    "textDocument": {
                        "uri": uri,
                        "languageId": "semaprax",
                        "version": version,
                        "text": source.decode(),
                    }
                },
            )
            return check_publication(uri, version, source)

        publication = open_doc(uri1, 1, SOURCE)
        diagnostic = next(
            d for d in publication["params"]["diagnostics"] if d["code"] == "SPX-P003"
        )
        params = action_params(uri1, diagnostic)
        client.send("textDocument/codeAction", params, 2)
        result = client.receive()
        self.assertEqual(result["id"], 2)
        self.assertEqual(len(result["result"]), 1)
        change = result["result"][0]["edit"]["documentChanges"][0]
        start = SOURCE.index(b"1i64") + 1
        self.assertEqual(
            change,
            {
                "textDocument": {"uri": uri1, "version": 1},
                "edits": [
                    {
                        "range": positions.Index(SOURCE, encoding).range(
                            start, start + 3
                        ),
                        "newText": "",
                    }
                ],
            },
        )

        second = ("// 😀\n" + SOURCE.decode()).encode()
        open_doc(uri2, 1, second)
        start = second.index("😀".encode())
        end = start + len("😀".encode())
        second_after = second[:start] + "é".encode() + second[end:]
        client.send(
            "textDocument/didChange",
            {
                "textDocument": {"uri": uri2, "version": 2},
                "contentChanges": [
                    {
                        "range": positions.Index(second, encoding).range(start, end),
                        "text": "é",
                    }
                ],
            },
        )
        check_publication(uri2, 2, second_after)

        # A stale edit does not displace the current source or diagnostic.
        client.send(
            "textDocument/didChange",
            {
                "textDocument": {"uri": uri1, "version": 1},
                "contentChanges": [{"text": "stale"}],
            },
        )
        client.send("textDocument/codeAction", params, 3)
        self.assertEqual(len(client.receive()["result"]), 1)

        invalid_range = {
            "start": {"line": 100, "character": 0},
            "end": {"line": 100, "character": 0},
        }
        client.send(
            "textDocument/didChange",
            {
                "textDocument": {"uri": uri1, "version": 2},
                "contentChanges": [{"range": invalid_range, "text": "x"}],
            },
        )
        self.assertEqual(client.receive()["method"], "window/logMessage")
        client.expect_clear(uri1)
        client.send("textDocument/codeAction", params, 4)
        self.assertEqual(client.receive()["result"], [])
        client.send(
            "textDocument/didChange",
            {
                "textDocument": {"uri": uri1, "version": 3},
                "contentChanges": [
                    {
                        "range": {
                            "start": {"line": 0, "character": 0},
                            "end": {"line": 0, "character": 0},
                        },
                        "text": "x",
                    }
                ],
            },
        )
        self.assertEqual(client.receive()["method"], "window/logMessage")
        recovered = SOURCE + b"// recovered\n"
        client.send(
            "textDocument/didChange",
            {
                "textDocument": {"uri": uri1, "version": 4},
                "contentChanges": [{"text": recovered.decode()}],
            },
        )
        current = check_publication(uri1, 4, recovered)
        client.send("textDocument/codeAction", params, 5)
        self.assertEqual(client.receive()["result"], [])
        current_diag = next(
            d for d in current["params"]["diagnostics"] if d["code"] == "SPX-P003"
        )
        client.send("textDocument/codeAction", action_params(uri1, current_diag), 6)
        self.assertEqual(
            client.receive()["result"][0]["edit"]["documentChanges"][0]["textDocument"],
            {"uri": uri1, "version": 4},
        )
        client.send("shutdown", {}, 7)
        self.assertEqual(client.receive(), {"jsonrpc": "2.0", "id": 7, "result": None})
        client.send("exit")
        self.assertEqual(client.proc.wait(timeout=30), 0)


if __name__ == "__main__":
    unittest.main()
