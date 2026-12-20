"""Opt-in end-to-end formatting and comment preservation regression."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).parent))
from test_live import Client
from test_formatting import apply


SOURCE = (
    "module comment_probe;\r\n"
    "// header 🐙\r\n"
    '@id("probe.account") record Account {\r\n'
    " // record inner café\r\n"
    ' @id("probe.account.id") id: i64, // field end Ω\r\n'
    ' @id("probe.account.balance") balance: i64,\r\n'
    "}\r\n"
    '@id("probe.kind") variant Kind {\r\n'
    " // variant inner λ\r\n"
    ' @id("probe.kind.first") First, // variant end 雪\r\n'
    ' @id("probe.kind.second") Second,\r\n'
    "}\r\n"
    '@id("probe.main") fn main() -> i64 { 42 } // function end 🎵\r\n'
    "// footer fin 🚀\r\n"
).encode()
COMMENTS = (
    "// header 🐙",
    "// record inner café",
    "// field end Ω",
    "// variant inner λ",
    "// variant end 雪",
    "// function end 🎵",
    "// footer fin 🚀",
)


def verified_revision(compiler, scratch, source):
    result = subprocess.run(
        [str(compiler), "check", "--batch-json"],
        input=json.dumps([source.decode()], ensure_ascii=False).encode(),
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        cwd=scratch,
        timeout=30,
    )
    if result.returncode != 0:
        raise AssertionError(
            "compiler rejected source: "
            + result.stderr.decode(errors="replace")
            + result.stdout.decode(errors="replace")
        )
    doc = json.loads(result.stdout)
    if doc["schema"] != "semaprax.check-batch.v1" or len(doc["items"]) != 1:
        raise AssertionError("invalid compiler result")
    item = doc["items"][0]
    if item["exit"] != 0:
        raise AssertionError("source was not accepted")
    footers = [row for row in item["rows"] if row.get("status") == "verified"]
    if len(footers) != 1:
        raise AssertionError("missing verified revision")
    return footers[0]["revision"]


@unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
class CommentFormattingTests(unittest.TestCase):
    def test_comments_survive_formatting_and_revision_is_stable(self):
        compiler = Path(os.environ["SPX"]).resolve()
        with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR")) as root:
            root = Path(root)
            scratch = root / "scratch"
            scratch.mkdir()
            document = root / "unsaved.spx"
            uri = document.as_uri()
            before = verified_revision(compiler, scratch, SOURCE)
            for encoding in ("utf-16", "utf-8"):
                with self.subTest(encoding=encoding):
                    client = Client(compiler, scratch)
                    try:
                        client.send(
                            "initialize",
                            {
                                "capabilities": {
                                    "general": {"positionEncodings": [encoding]}
                                }
                            },
                            1,
                        )
                        init = client.receive()
                        self.assertEqual(
                            init["result"]["capabilities"]["positionEncoding"], encoding
                        )
                        client.send("initialized", {})
                        client.send(
                            "textDocument/didOpen",
                            {
                                "textDocument": {
                                    "uri": uri,
                                    "languageId": "semaprax",
                                    "version": 1,
                                    "text": SOURCE.decode(),
                                }
                            },
                        )
                        publication = client.receive()
                        self.assertEqual(
                            publication["method"], "textDocument/publishDiagnostics"
                        )
                        self.assertEqual(publication["params"]["uri"], uri)
                        params = {
                            "textDocument": {"uri": uri},
                            "options": {"tabSize": 4, "insertSpaces": True},
                        }
                        client.send("textDocument/formatting", params, 2)
                        response = client.receive()
                        self.assertEqual(response["id"], 2)
                        edits = response["result"]
                        self.assertTrue(edits)
                        canonical = apply(SOURCE, edits, encoding)
                        for comment in COMMENTS:
                            self.assertEqual(
                                canonical.count(comment.encode()), 1, comment
                            )
                        self.assertEqual(
                            verified_revision(compiler, scratch, canonical), before
                        )
                        client.send(
                            "textDocument/didChange",
                            {
                                "textDocument": {"uri": uri, "version": 2},
                                "contentChanges": [{"text": canonical.decode()}],
                            },
                        )
                        self.assertEqual(
                            client.receive()["method"],
                            "textDocument/publishDiagnostics",
                        )
                        client.send("textDocument/formatting", params, 3)
                        self.assertEqual(
                            client.receive(), {"jsonrpc": "2.0", "id": 3, "result": []}
                        )
                        client.send("shutdown", {}, 4)
                        self.assertEqual(client.receive()["result"], None)
                        client.send("exit")
                        self.assertEqual(client.proc.wait(timeout=30), 0)
                    finally:
                        client.close()
                    self.assertFalse(document.exists())


if __name__ == "__main__":
    unittest.main()
