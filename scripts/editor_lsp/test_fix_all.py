"""Whole-document repair negotiation, snapshot binding, and live replay."""

from copy import deepcopy
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

import actions
from positions import Index
from session import Server
import test_actions as fixtures
from test_live import Client


KIND = "source.fixAll.semaprax"


def capabilities(encoding="utf-16"):
    return {
        "general": {"positionEncodings": [encoding]},
        "workspace": {"workspaceEdit": {"documentChanges": True}},
        "textDocument": {
            "codeAction": {
                "codeActionLiteralSupport": {
                    "codeActionKind": {"valueSet": ["quickfix", KIND]}
                }
            }
        },
    }


def request(uri, version):
    pos = dict(line=0, character=0)
    return {
        "textDocument": dict(uri=uri, version=version),
        "range": dict(start=pos.copy(), end=pos.copy()),
        "context": dict(only=[KIND], diagnostics=[]),
    }


class WholeDocument(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.compiler = self.root / "compiler"
        self.compiler.write_text("fixture")
        self.pub = fixtures.publication()
        self.params = request(fixtures.URI, 7)
        self.suggestion = fixtures.report()
        self.preview = dict(
            self.suggestion,
            operation="preview",
            projection=dict(
                status="valid",
                source=fixtures.SOURCE.replace(b"1i64", b"1").decode(),
                candidate_sha256=self.suggestion["projection"]["candidate_sha256"],
                warnings=0,
            ),
        )

    def test_negotiation(self):
        def negotiate(caps):
            return Server(Mock()).initialize({"capabilities": caps})["capabilities"][
                "codeActionProvider"
            ]

        self.assertEqual(
            negotiate(capabilities()), {"codeActionKinds": ["quickfix", KIND]}
        )
        c = capabilities()
        c["workspace"]["workspaceEdit"]["documentChanges"] = 1
        self.assertIs(negotiate(c), False)
        for kinds in (["quickfix"], ["source.fixAll"], KIND, [KIND, True], [], None):
            c = capabilities()
            c["textDocument"]["codeAction"]["codeActionLiteralSupport"][
                "codeActionKind"
            ]["valueSet"] = kinds
            self.assertIs(negotiate(c), True)

    def test_scoped_clients_do_not_negotiate(self):
        for scope in ("project", "group"):
            server = Server(Mock())
            setattr(server, scope, Mock(contracts=False))
            response = server.initialize({"capabilities": capabilities()})
            self.assertIs(response["capabilities"]["codeActionProvider"], True)
            self.assertFalse(server.fix_all)

    def offer(self, version=7):
        responses = [
            (0, json.dumps(v).encode() + b"\n") for v in (self.suggestion, self.preview)
        ]
        with patch.object(actions._resident, "invoke", side_effect=responses) as invoke:
            result = actions.offer(
                self.compiler,
                self.root,
                fixtures.SOURCE,
                "utf-16",
                self.pub,
                self.params,
                fix_all_version=version,
            )
            if result:
                self.assertEqual(invoke.call_count, 2)
                self.assertEqual(
                    invoke.call_args.args[0][2:],
                    [
                        "preview",
                        self.preview["source_sha256"],
                        self.preview["projection"]["candidate_sha256"],
                    ],
                )
            return result

    def test_document_action_accepts_empty_or_current_echo(self):
        self.assertEqual(self.offer(None), [])
        del self.params["textDocument"]["version"]
        for selected in ([], deepcopy(self.pub["params"]["diagnostics"])):
            self.params["context"]["diagnostics"] = selected
            [action] = self.offer()
            self.assertEqual(action["kind"], KIND)
            self.assertNotIn("command", action)
            [change] = action["edit"]["documentChanges"]
            self.assertEqual(change["textDocument"], dict(uri=fixtures.URI, version=7))
            self.assertEqual(change["edits"][0]["newText"], "")

    def test_context_and_authority(self):
        self.assertEqual(self.offer(8), [])
        for mutate in (
            lambda p: p["textDocument"].update(uri="file:///other"),
            lambda p: p["textDocument"].update(version=True),
            lambda p: p["textDocument"].update(version=8),
            lambda p: p["range"]["start"].update(character=1),
            lambda p: p["range"]["end"].update(character=100),
            lambda p: p["context"].pop("diagnostics"),
            lambda p: p["context"].update(only=["source.fixAll"]),
            lambda p: p["context"].update(only=[KIND, "quickfix"]),
            lambda p: p["context"].update(
                diagnostics=[self.pub["params"]["diagnostics"][0]] * 2
            ),
        ):
            self.params = request(fixtures.URI, 7)
            mutate(self.params)
            self.assertEqual(self.offer(), [])
        self.params = request(fixtures.URI, 7)
        for field, value in (("version", 6), ("source", "stale"), ("span", [1, 1])):
            selected = deepcopy(self.pub["params"]["diagnostics"])
            selected[0]["data"][field] = value
            self.params["context"]["diagnostics"] = selected
            self.assertEqual(self.offer(), [])

    def test_lint_unsupported_and_unknown_rows(self):
        for mutate in (
            lambda row: row.update(severity=2),
            lambda row: row.update(code="SPX-E999"),
            lambda row: row["data"].update(lintEpoch=3),
        ):
            self.pub = fixtures.publication()
            rows = self.pub["params"]["diagnostics"]
            rows.append(deepcopy(rows[0]))
            mutate(rows[-1])
            self.assertEqual(self.offer(), [])

    def test_preview_must_match_complete_candidate(self):
        for key, value in (
            ("source", ""),
            ("candidate_sha256", "stale"),
            ("warnings", False),
            ("status", "rejected"),
        ):
            good = self.preview["projection"].copy()
            self.preview["projection"][key] = value
            self.assertEqual(self.offer(), [])
            self.preview["projection"] = good
        self.suggestion["projection"]["edits"] *= 129
        self.assertEqual(self.offer(), [])


@unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
class LiveRepair(unittest.TestCase):
    def test_versioned_source_action(self):
        for encoding in ("utf-8", "utf-16"):
            with self.subTest(encoding=encoding), tempfile.TemporaryDirectory() as root:
                file = Path(root) / "unsaved.spx"
                scratch = Path(root) / "scratch"
                scratch.mkdir()
                client = Client(Path(os.environ["SPX"]), scratch)
                try:
                    self.exercise(client, file.as_uri(), encoding)
                finally:
                    client.close()
                self.assertFalse(file.exists())

    def exercise(self, client, uri, encoding):
        client.send("initialize", {"capabilities": capabilities(encoding)}, 1)
        self.assertIn(
            KIND,
            client.receive()["result"]["capabilities"]["codeActionProvider"][
                "codeActionKinds"
            ],
        )
        client.send("initialized", {})
        text = (
            "# first 🧪\r\n"
            + "  # α\r\n" * 11
            + 'module sample;\r\n@id("main") fn main() -> i64 { 1 }\r\n'
        )
        client.send(
            "textDocument/didOpen",
            {
                "textDocument": dict(
                    uri=uri, languageId="semaprax", version=1, text=text
                )
            },
        )
        first = client.receive()["params"]["diagnostics"]
        self.assertEqual(first[0]["code"], "SPX-P001")
        params = request(uri, 1)
        client.send("textDocument/codeAction", params, 2)
        [action] = client.receive()["result"]
        [change] = action["edit"]["documentChanges"]
        self.assertEqual(change["textDocument"], params["textDocument"])
        edits = change["edits"]
        self.assertEqual(len(edits), 12)
        candidate = text.encode()
        index = Index(candidate, encoding)
        for edit in reversed(edits):
            span = edit["range"]
            start = index.offset(span["start"])
            end = index.offset(span["end"])
            candidate = candidate[:start] + edit["newText"].encode() + candidate[end:]
        self.assertEqual(candidate, text.replace("#", "//").encode())

        def send_change(version, new):
            client.send(
                "textDocument/didChange",
                dict(
                    textDocument=dict(uri=uri, version=version),
                    contentChanges=[{"text": new}],
                ),
            )
            return client.receive()["params"]["diagnostics"]

        self.assertTrue(send_change(2, text))
        client.send("textDocument/codeAction", params, 3)
        self.assertEqual(client.receive()["result"], [])
        params["textDocument"]["version"] = 2
        params["context"]["diagnostics"] = first
        client.send("textDocument/codeAction", params, 4)
        self.assertEqual(client.receive()["result"], [])
        self.assertEqual(send_change(3, candidate.decode()), [])
        client.send("textDocument/codeAction", request(uri, 3), 5)
        self.assertEqual(client.receive()["result"], [])
        # No partial action on a valid marker plus an unsupported error,
        # or a document exceeding the ordinary edit count.
        for version, bad in [
            (4, text.replace("{ 1 }", "{ unknown }")),
            (
                5,
                "# sentence\n" * 129
                + 'module sample;\n@id("main") fn main() -> i64 { 1 }\n',
            ),
        ]:
            self.assertTrue(send_change(version, bad))
            client.send("textDocument/codeAction", request(uri, version), version + 2)
            self.assertEqual(client.receive()["result"], [])
        client.send("shutdown", {}, 8)
        self.assertIsNone(client.receive()["result"])
        client.send("exit")
        self.assertEqual(client.proc.wait(timeout=30), 0)
