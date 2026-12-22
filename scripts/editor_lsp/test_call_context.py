"""Argument help on grouped snapshots, with strict batch and live wire checks."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import Mock

import call_context
import module_context
import modules
from positions import Index
from session import Server
from test_live import Client
from test_module_signatures import A, B, fixture
from wire import compact

PROVIDER = b'module core;\n@id("core.score") fn score(left:i64, right:i64)->i64 { left + right }\n@id("core.main") fn main()->i64 { 0 }\n'
CONSUMER = (
    'module app;\nuse function @id("core.score") from core as compute;\n'
    '@id("app.compare") fn compare(a:i64,b:i64)->i64 { a + b }\n'
    '@id("app.main") fn main()->i64 { // 🌱\n compute(compare(1, 2), 3) }\n'
).encode()


def request(sources, points):
    return compact({"modules": [s.decode() for s in sources], "queries": points})


class ContextTests(unittest.TestCase):
    def test_batch_interns_and_preserves_order(self):
        worker = Mock()
        worker.review.return_value = (fixture(), [])
        p, q = B.index(b"3)"), B.index(b"1,")
        raw = request([A, B], [[1, p], [1, q], [1, p]])
        result = call_context.answer(raw, 4096, worker)
        worker.review.assert_called_once_with([A, B])
        schema, binding, targets, calls, answers = json.loads(result)
        self.assertEqual(
            (schema, binding), (call_context.SCHEMA, module_context.digest(raw))
        )
        self.assertEqual(len(targets), 1)
        self.assertEqual([row[-1] for row in calls], [0, 0])
        self.assertEqual(answers, [[0, 1], [1, 0], [0, 1]])
        self.assertEqual(result, call_context.answer(raw, len(result), worker))
        with self.assertRaises(ValueError):
            call_context.answer(raw, len(result) - 1, worker)
        self.assertNotEqual(
            binding, json.loads(call_context.answer(raw + b"\n", 4096, worker))[1]
        )
        with self.assertRaises(ValueError):
            call_context.answer(request([A, B], [[1, p], [0, 0]]), 4096, worker)
        with self.assertRaises(ValueError):
            call_context.answer(request([A + b" ", B], [[1, p]]), 4096, worker)

    def test_unsupported_inner_call_blocks_outer_answer(self):
        report = fixture()
        report["calls"][1]["target"] = "calc.bad"
        worker = Mock()
        worker.review.return_value = (modules.Projection(dict(report), [A, B]), [])
        with self.assertRaises(ValueError):
            call_context.answer(request([A, B], [[1, B.index(b"3)")]]), 4096, worker)

    def test_reject_before_submission(self):
        worker = Mock()
        for points in (
            [],
            [[0, True]],
            [[True, 0]],
            [[1, 1]] * 129,
            [[1, -1]],
            [[2, 0]],
            [[0, 2]],
            [[0, 0, 0]],
        ):
            with self.subTest(points=points), self.assertRaises(ValueError):
                call_context.answer(request(["🌱".encode(), B], points), 4096, worker)
        for raw in (
            b'{"modules":[],"modules":[]}',
            b'{"modules":["a","b"],"queries":[[0,0]],"path":"/tmp"}',
        ):
            with self.assertRaises(ValueError):
                call_context.answer(raw, 4096, worker)
        worker.review.assert_not_called()

    def test_standalone(self):
        server = Server(Mock())
        caps = server.initialize({})["capabilities"]
        server.dispatch({"method": "initialized", "params": {}})
        self.assertNotIn("inlayHintProvider", caps)
        self.assertEqual(
            server.dispatch(
                {"method": "textDocument/inlayHint", "id": 2, "params": {}}
            )["error"]["code"],
            -32601,
        )
        self.assertEqual(caps["signatureHelpProvider"]["triggerCharacters"], ["(", ","])
        self.assertFalse(caps["completionProvider"]["resolveProvider"])
        for method, empty in [
            ("textDocument/signatureHelp", None),
            ("textDocument/completion", []),
        ]:
            params = {
                "textDocument": {"uri": "untitled:other"},
                "position": {"line": 0, "character": 0},
            }
            answer = server.dispatch({"method": method, "id": 3, "params": params})
            self.assertEqual(answer["result"], empty)


@unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
class AssistanceLive(unittest.TestCase):
    def setUp(self):
        self.compiler = Path(os.environ["SPX"]).resolve()
        temp = tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR"))
        self.addCleanup(temp.cleanup)
        self.scratch = Path(temp.name)

    def test_cli(self):
        raw = request(
            [PROVIDER, CONSUMER],
            [[1, CONSUMER.index(b"2)")], [1, CONSUMER.index(b"3)")]],
        )
        cmd = [
            sys.executable,
            "-I",
            "-S",
            "-B",
            str(Path(call_context.__file__).resolve()),
            "--compiler",
            str(self.compiler),
            "--scratch",
            str(self.scratch),
            "--max-bytes",
        ]

        def run(limit):
            return subprocess.run(
                cmd + [str(limit)],
                input=raw,
                capture_output=True,
                timeout=30,
                cwd=self.scratch,
            )

        ok = run(4096)
        self.assertEqual(ok.returncode, 0, ok.stderr)
        _, binding, targets, calls, answers = json.loads(ok.stdout)
        self.assertEqual(binding, module_context.digest(raw))
        self.assertEqual([row[0] for row in targets], ["app.compare", "core.score"])
        self.assertEqual([row[3] for row in calls], ["compare", "compute"])
        self.assertEqual(answers, [[0, 1], [1, 1]])
        failed = run(len(ok.stdout) - 1)
        self.assertNotEqual(failed.returncode, 0)
        self.assertEqual(failed.stdout, b"")

    def test_group(self):
        for encoding in ("utf-8", "utf-16"):
            with self.subTest(encoding=encoding):
                client = Client(self.compiler, self.scratch)
                try:
                    self.exercise(client, encoding)
                finally:
                    client.close()

    def exercise(self, client, encoding):
        uris = ["untitled:provider", "untitled:consumer"]
        seq = 0

        def ask(method, params):
            nonlocal seq
            seq += 1
            client.send(method, params, seq)
            response = client.receive()
            self.assertEqual(response.get("id"), seq, response)
            self.assertNotIn("error", response)
            return response["result"]

        def publication(uri, code=None):
            data = client.receive()
            self.assertEqual(data["method"], "textDocument/publishDiagnostics")
            self.assertEqual(data["params"]["uri"], uri)
            self.assertEqual(
                [d["code"] for d in data["params"]["diagnostics"]],
                [] if code is None else [code],
            )

        caps = ask(
            "initialize",
            {
                "capabilities": {"general": {"positionEncodings": [encoding]}},
                "initializationOptions": {"semapraxModules": uris},
            },
        )["capabilities"]
        self.assertEqual(caps["positionEncoding"], encoding)
        for name in ("inlayHint", "completion", "signatureHelp"):
            self.assertTrue(caps[name + "Provider"])
        client.send("initialized", {})
        index = Index(CONSUMER, encoding)
        doc = {"uri": uris[1], "version": 1}
        start = CONSUMER.index(b"compute(")
        end = start + 7

        def query(needle, version=1):
            return ask(
                "textDocument/signatureHelp",
                {
                    "textDocument": dict(doc, version=version),
                    "position": index.position(CONSUMER.index(needle)),
                },
            )

        def complete():
            return ask(
                "textDocument/completion",
                {"textDocument": doc, "position": index.position(start + 3)},
            )

        def hints():
            return ask(
                "textDocument/inlayHint",
                {
                    "textDocument": doc,
                    "range": index.range(start, CONSUMER.index(b"3)")),
                },
            )

        for n in (1, 0):
            client.send(
                "textDocument/didOpen",
                {
                    "textDocument": dict(
                        uri=uris[n],
                        version=1,
                        languageId="semaprax",
                        text=[PROVIDER, CONSUMER][n].decode(),
                    )
                },
            )
            if n == 1:
                publication(uris[1], "modules-incomplete")
                self.assertIsNone(query(b"3)"))
                self.assertEqual(complete(), [])
                self.assertEqual(hints(), [])
        for uri in uris:
            publication(uri)
        self.assertIsNone(query(b"3)", version=2))
        inner = query(b"2)")
        self.assertEqual(inner["signatures"][0]["documentation"], "app.compare")
        self.assertEqual(inner["activeParameter"], 1)
        outer = query(b"3)")
        self.assertEqual(
            outer["signatures"][0]["label"], "compute(left: i64, right: i64) -> i64"
        )
        self.assertEqual(outer["activeParameter"], 1)
        self.assertEqual([h["label"] for h in hints()], ["left:", "a:", "b:"])
        self.assertEqual(
            complete(),
            [
                dict(
                    label="compare",
                    kind=3,
                    detail="app.compare",
                    textEdit=dict(range=index.range(start, end), newText="compare"),
                )
            ],
        )
        for version, text in (
            (2, b"module ?"),
            (3, PROVIDER.replace(b"right", b"new_right")),
        ):
            client.send(
                "textDocument/didChange",
                {
                    "textDocument": dict(uri=uris[0], version=version),
                    "contentChanges": [{"text": text.decode()}],
                },
            )
            for uri in uris:
                publication(uri, "modules-unavailable" if version == 2 else None)
            if version == 2:
                self.assertIsNone(query(b"3)"))
                self.assertEqual(complete(), [])
                self.assertEqual(hints(), [])
        self.assertEqual(
            query(b"3)")["signatures"][0]["parameters"][1]["label"], "new_right: i64"
        )
        ask("shutdown", None)
        client.send("exit")
        self.assertEqual(client.proc.wait(timeout=10), 0)
