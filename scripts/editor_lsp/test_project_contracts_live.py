"""Checked closed providers and unsaved contract changes over real LSP stdio."""

import os
from pathlib import Path
import tempfile
import unittest

from positions import Index
from projection import digest
from test_live import Client


@unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
class ContractLive(unittest.TestCase):
    def test_closed_project_provider_unsaved_change_rejection_and_discard(self):
        compiler = Path(os.environ["SPX"]).resolve()
        sample = Path(__file__).resolve().parents[2] / "examples/calculator-project"
        with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR")) as temp:
            root = Path(temp) / "host #1"
            (root / "src").mkdir(parents=True)
            scratch = Path(temp) / "scratch"
            scratch.mkdir()
            for filename in (
                "semaprax.toml",
                "src/app.spx",
                "src/core.spx",
                "src/tests.spx",
            ):
                (root / filename).write_bytes((sample / filename).read_bytes())
            for encoding, flags, markdown in (
                ("utf-16", ("--project-contracts",), False),
                ("utf-16", ("--project-contracts", "--project-session"), True),
                (
                    "utf-8",
                    ("--project-contracts", "--project-session", "--project-wide"),
                    False,
                ),
            ):
                with self.subTest(encoding=encoding, flags=flags):
                    client = Client(
                        compiler,
                        scratch,
                        project=root / "semaprax.toml",
                        project_flags=flags,
                    )
                    try:
                        self.exercise(client, root, encoding, markdown)
                    finally:
                        client.close()

    def exercise(self, client, root, encoding, markdown):
        serial = 0

        def ask(method, **params):
            nonlocal serial
            serial += 1
            client.send(method, params, serial)
            response = client.receive()
            self.assertEqual(response.get("id"), serial, response)
            self.assertNotIn("error", response)
            return response["result"]

        def at(path, source, needle):
            return {
                "textDocument": {"uri": path.as_uri()},
                "position": Index(source, encoding).position(source.index(needle)),
            }

        app, core = root / "src/app.spx", root / "src/core.spx"
        source, provider = app.read_bytes(), core.read_bytes()
        method = "semaprax/contract"
        hover = "textDocument/hover"
        caps = ask(
            "initialize",
            capabilities={
                "general": {"positionEncodings": [encoding]},
                "textDocument": {
                    "diagnostic": {},
                    **({"hover": {"contentFormat": ["markdown"]}} if markdown else {}),
                },
            },
        )["capabilities"]
        self.assertTrue(caps["experimental"]["semapraxContractProvider"])
        client.send("initialized", {})
        call = at(app, source, b"divide(4")
        base = ask(method, **call)
        self.assertEqual(base["target"], "calculator.divide")
        self.assertEqual(base["proof"], "not_requested")
        self.assertEqual(base["status"], "project_checked")
        self.assertEqual(base["source_sha256"], digest(provider))
        self.assertEqual(base["declaration"]["uri"], core.as_uri())
        right = b"right != 0"
        left = provider.index(right)
        self.assertEqual(
            base["clauses"],
            [
                dict(
                    phase="requires",
                    ordinal=0,
                    text=right.decode(),
                    range=Index(provider, encoding).range(left, left + len(right)),
                )
            ],
        )
        self.assertTrue(base["header"]["text"].endswith("requires right != 0\n"))
        self.assertNotIn("left / right", base["header"]["text"])
        for selection in (
            at(app, source, b"calculator.divide"),
            at(app, source, b"divide;"),
            at(core, provider, b"divide(left"),
            at(core, provider, b"calculator.divide"),
        ):
            self.assertEqual(ask(method, **selection), base)
        self.assertEqual(ask(method, **at(app, source, b"add(multiply"))["clauses"], [])
        info = ask(hover, **call)
        self.assertEqual(
            info["contents"]["kind"], "markdown" if markdown else "plaintext"
        )
        if markdown:
            self.assertTrue(info["contents"]["value"].startswith("```\n"))
            self.assertTrue(info["contents"]["value"].endswith("\n```"))
        self.assertIn("requires right != 0", info["contents"]["value"])
        self.assertNotIn("left / right", info["contents"]["value"])
        self.assertIn("Proof not requested.", info["contents"]["value"])
        self.assertEqual(info["range"]["start"], call["position"])

        change = provider.replace(
            right,
            "right != 0\n    requires left >= 0\n    ensures result >= 0".encode(),
        )
        client.send(
            "textDocument/didOpen",
            dict(
                textDocument=dict(
                    uri=core.as_uri(),
                    languageId="semaprax",
                    version=1,
                    text=change.decode(),
                )
            ),
        )
        changed = ask(method, **call)
        self.assertNotEqual(base["project_revision"], changed["project_revision"])
        self.assertEqual(changed["source_sha256"], digest(change))
        self.assertEqual(
            [(c["phase"], c["ordinal"], c["text"]) for c in changed["clauses"]],
            [
                ("requires", 0, "right != 0"),
                ("requires", 1, "left >= 0"),
                ("ensures", 0, "result >= 0"),
            ],
        )
        self.assertIn("ensures result >= 0", ask(hover, **call)["contents"]["value"])
        stale = at(core, change, b"divide(left")
        stale["textDocument"]["version"] = 0
        self.assertIsNone(ask(method, **stale))
        client.send(
            "textDocument/didChange",
            dict(
                textDocument=dict(uri=core.as_uri(), version=2),
                contentChanges=[
                    {"text": change.decode().replace("right != 0", "missing != 0")}
                ],
            ),
        )
        self.assertIsNone(ask(method, **call))
        self.assertIsNone(ask(hover, **call))
        client.send("textDocument/didClose", {"textDocument": {"uri": core.as_uri()}})
        self.assertEqual(ask(method, **call), base)
        self.assertEqual(core.read_bytes(), provider)
        ask("shutdown")
        client.send("exit")
        self.assertEqual(client.proc.wait(timeout=10), 0)
