"""Opt-in real-compiler group rename, replay and CLI controls."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from positions import Index, changes
from test_live import Client

PROVIDER = b'module core;\n@id("core.score") fn score(x:i64)->i64 { x }\n@id("core.main") fn main()->i64 { 0 }\n'
CONSUMER = b'module app;\nuse function @id("core.score") from core as score;\n@id("app.main") fn main()->i64 { score(1) + score(2) }\n'


@unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
class ModuleRenameLive(unittest.TestCase):
    def test_group_rename_and_cli(self):
        compiler = Path(os.environ["SPX"]).resolve()
        with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR")) as root:
            root = Path(root)
            scratch = root / "scratch"
            scratch.mkdir()
            uris = [(root / "provider.spx").as_uri(), (root / "consumer.spx").as_uri()]
            for encoding in ("utf-16", "utf-8"):
                with self.subTest(encoding=encoding):
                    client = Client(compiler, scratch)
                    try:
                        self.exercise(client, uris, encoding)
                    finally:
                        client.close()
            command = [
                sys.executable,
                "-I",
                "-B",
                str(Path(__file__).with_name("module_rename.py").resolve()),
                "--direct-only",
                "--compiler",
                str(compiler),
                "--scratch",
                str(scratch),
                "--id",
                "core.score",
                "--name",
                "estimate",
                "--max-bytes",
                "65536",
            ]
            request = json.dumps(
                {"modules": [PROVIDER.decode(), CONSUMER.decode()]}
            ).encode()
            result = subprocess.run(
                command,
                input=request,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                cwd=scratch,
                timeout=60,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertTrue(result.stdout.endswith(b"\n"))
            report = json.loads(result.stdout)
            self.assertEqual(report[0], "semaprax.module-rename.v1")
            self.assertEqual(report[3:5], ["core.score", "estimate"])
            self.assertEqual([row[0] for row in report[5]], [0, 1, 1, 1])
            command[-1] = str(len(result.stdout) - 1)
            refusal = subprocess.run(
                command,
                input=request,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                cwd=scratch,
                timeout=60,
            )
            self.assertNotEqual(refusal.returncode, 0)
            self.assertEqual(refusal.stdout, b"")

    def exercise(self, client, uris, encoding):
        serial = 0

        def request(method, params):
            nonlocal serial
            serial += 1
            client.send(method, params, serial)
            reply = client.receive()
            self.assertEqual(reply.get("id"), serial, reply)
            self.assertNotIn("error", reply)
            return reply["result"]

        def pub(uri, code=None):
            reply = client.receive()
            self.assertEqual(reply["method"], "textDocument/publishDiagnostics")
            self.assertEqual(reply["params"]["uri"], uri)
            rows = reply["params"]["diagnostics"]
            if code:
                self.assertTrue(any(r.get("code") == code for r in rows), rows)
            else:
                self.assertEqual(rows, [])

        request(
            "initialize",
            {
                "capabilities": {
                    "general": {"positionEncodings": [encoding]},
                    "workspace": {"workspaceEdit": {"documentChanges": True}},
                },
                "initializationOptions": {
                    "semapraxModules": uris,
                    "semapraxModuleProfile": "direct",
                },
            },
        )
        client.send("initialized", {})
        for i, source in enumerate((PROVIDER, CONSUMER)):
            client.send(
                "textDocument/didOpen",
                {
                    "textDocument": {
                        "uri": uris[i],
                        "languageId": "semaprax",
                        "version": 1,
                        "text": source.decode(),
                    }
                },
            )
            if i == 0:
                pub(uris[0], "modules-incomplete")
            else:
                pub(uris[0])
                pub(uris[1])
        point = {
            "textDocument": {"uri": uris[1]},
            "position": Index(CONSUMER, encoding).position(CONSUMER.index(b"score(1)")),
        }
        self.assertEqual(
            request("textDocument/prepareRename", point)["placeholder"], "score"
        )
        edit = request("textDocument/rename", {**point, "newName": "estimate"})
        self.assertEqual(
            [c["textDocument"] for c in edit["documentChanges"]],
            [{"uri": uris[0], "version": 1}, {"uri": uris[1], "version": 1}],
        )
        sources = [PROVIDER, CONSUMER]
        for i, change in enumerate(edit["documentChanges"]):
            edits = [
                {"range": e["range"], "text": e["newText"]}
                for e in reversed(change["edits"])
            ]
            sources[i] = changes(sources[i], edits, encoding)
        self.assertIn(b"fn estimate(", sources[0])
        self.assertIn(b"as estimate;", sources[1])
        self.assertEqual(sources[1].count(b"estimate("), 2)
        for i in range(2):
            client.send(
                "textDocument/didChange",
                {
                    "textDocument": {"uri": uris[i], "version": 2},
                    "contentChanges": [{"text": sources[i].decode()}],
                },
            )
            # The provider is imported by ID. The old alias remains valid
            # while the client is between the two document updates.
            pub(uris[i])
            if i == 0:
                current = request("textDocument/definition", point)
                self.assertEqual(current["uri"], uris[0])
                self.assertEqual(
                    current["range"],
                    Index(sources[0], encoding).range(
                        sources[0].index(b"estimate("),
                        sources[0].index(b"estimate(") + 8,
                    ),
                )
        newpoint = {
            "textDocument": {"uri": uris[1]},
            "position": Index(sources[1], encoding).position(
                sources[1].index(b"estimate(1)")
            ),
        }
        self.assertEqual(request("textDocument/definition", newpoint)["uri"], uris[0])
        self.assertIsNone(request("shutdown", {}))
        client.send("exit")
        self.assertEqual(client.proc.wait(timeout=30), 0)


if __name__ == "__main__":
    unittest.main()
