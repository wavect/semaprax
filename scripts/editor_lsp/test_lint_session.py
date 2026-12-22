"""Live framed requests against the standalone editor, including reopens."""

import os
from pathlib import Path
import tempfile
import unittest

from test_live import Client, action_params

URI = "untitled:lint"
SOURCE = 'module advice;\n@id("app.main") fn main() -> i64 { let _hint = 8; _hint + _hint }\n'


@unittest.skipUnless(os.environ.get("SPX"), "set SPX to a trusted compiler")
class Live(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.seq = 0

    def request(self, method, params, error=None):
        self.seq += 1
        self.client.send(method, params, self.seq)
        msg = self.client.receive()
        self.assertEqual(msg.get("id"), self.seq, msg)
        if error is not None:
            self.assertEqual(msg.get("error", {}).get("code"), error, msg)
        else:
            self.assertIn("result", msg)
            return msg["result"]

    def start(self, pull=False, compact=False, enabled=True):
        self.client = Client(
            os.environ["SPX"],
            self.root,
            project_flags=["--lint-review"] if enabled else [],
        )
        self.addCleanup(self.client.close)
        self.push = not pull
        client = {"workspace": {"workspaceEdit": {"documentChanges": not compact}}}
        options = {}
        if pull:
            client["textDocument"] = {"diagnostic": {}}
            options["semapraxDiagnosticProfile"] = "compact" if compact else "full"
        if enabled:
            self.request(
                "initialize",
                {
                    "capabilities": client,
                    "initializationOptions": {"semapraxModules": []},
                },
                -32602,
            )
        caps = self.request(
            "initialize", {"capabilities": client, "initializationOptions": options}
        )["capabilities"]
        self.assertEqual(
            caps.get("experimental", {}).get("semapraxLintReviewProvider", False),
            enabled,
        )
        self.client.send("initialized", {})

    def sync(self, version, source, opening=False):
        td = {"uri": URI, "version": version}
        if opening:
            self.client.send(
                "textDocument/didOpen",
                {"textDocument": {**td, "text": source, "languageId": "semaprax"}},
            )
        else:
            self.client.send(
                "textDocument/didChange",
                dict(textDocument=td, contentChanges=[{"text": source}]),
            )
        if self.push:
            msg = self.client.receive()
            self.assertEqual(msg["method"], "textDocument/publishDiagnostics")
            self.assertEqual(msg["params"]["version"], version)
            return msg["params"]["diagnostics"]
        return self.request("textDocument/diagnostic", dict(textDocument=td))

    def lint(self, v, error=None, **extra):
        return self.request(
            "semaprax/lintReview",
            dict(textDocument=dict(uri=URI, version=v), **extra),
            error,
        )

    def delta(self, v, previous, error=None):
        return self.request(
            "semaprax/lintDelta",
            dict(textDocument=dict(uri=URI, version=v), previousVersion=previous),
            error,
        )

    def stop(self):
        self.request("shutdown", None)
        self.client.send("exit")
        self.assertEqual(self.client.proc.wait(timeout=10), 0)
        self.assertEqual(self.client.proc.stderr.read(), b"")
        self.assertEqual(list(self.root.iterdir()), [])

    def test_push_repair_and_adjacent_deltas(self):
        self.start()
        (diagnostic,) = self.sync(1, SOURCE, True)
        self.assertEqual(diagnostic["code"], "SPX-LINT002")
        params = action_params(URI, diagnostic)
        self.assertEqual(self.lint(1)["total"], 1)
        self.delta(1, 0, -32803)
        (action,) = self.request("textDocument/codeAction", params)
        (change,) = action["edit"]["documentChanges"]
        self.assertEqual(change["textDocument"], {"uri": URI, "version": 1})
        self.assertEqual(len(change["edits"]), 3)
        self.sync(2, SOURCE.replace("_hint", "_other"))
        result = self.delta(2, 1)
        self.assertFalse(result["passed"])
        self.assertEqual(
            result["counts"], dict(added=1, removed=1, dropped=0, retained=0)
        )
        self.assertEqual(self.request("textDocument/codeAction", params), [])
        self.sync(3, SOURCE.replace("_hint", "other"))
        self.assertTrue(self.delta(3, 2)["passed"])
        self.delta(3, 1, -32801)
        self.lint(2, -32801)
        bad = self.sync(4, SOURCE.replace("_hint +", "missing +"))
        self.assertTrue(any(x["severity"] == 1 for x in bad))
        self.assertFalse(any(x["code"].startswith("SPX-LINT") for x in bad))
        self.lint(4, -32803)
        self.sync(5, SOURCE)
        self.delta(5, 3, -32803)
        self.client.send("textDocument/didClose", {"textDocument": {"uri": URI}})
        self.assertEqual(self.client.receive()["params"]["diagnostics"], [])
        self.lint(5, -32801)
        self.sync(1, SOURCE, True)
        self.assertEqual(self.request("textDocument/codeAction", params), [])
        self.delta(1, 5, -32803)
        self.stop()

    def test_full_pull_save_resync_and_pages(self):
        self.start(pull=True)
        text = 'module advice;\n@id("api.f") fn f(x:i64)->i64 { 2 }\n@id("app.main") fn main()->i64 { 0 }\n'
        report = self.sync(1, text, True)
        self.assertEqual(len(report["items"]), 2)
        td = dict(uri=URI)
        self.client.send("textDocument/didSave", dict(textDocument=td, text=text))
        same = self.request(
            "textDocument/diagnostic",
            dict(textDocument=td, previousResultId=report["resultId"]),
        )
        self.assertEqual(same, dict(kind="unchanged", resultId=report["resultId"]))
        first = self.lint(1, limit=1)
        self.assertEqual(len(first["items"]), 1)
        second = self.lint(1, cursor=first["nextCursor"])
        self.assertIsNone(second["nextCursor"])
        self.assertEqual(len(second["items"]), 1)
        self.assertEqual(
            self.lint(1, function="api.f", code="SPX-LINT004")["matched"], 1
        )
        self.sync(2, "// moved\n" + text)
        self.assertEqual(self.delta(2, 1)["counts"]["retained"], 2)
        self.lint(2, -32801, cursor=first["nextCursor"])
        self.client.send("textDocument/didSave", dict(textDocument=td, text="stale"))
        self.assertEqual(self.client.receive()["method"], "window/logMessage")
        self.lint(2, -32801)
        self.delta(2, 1, -32801)
        self.sync(3, text)
        self.delta(3, 2, -32803)
        self.stop()

    def test_compact_workspace_pull_and_incomplete(self):
        self.start(pull=True, compact=True)
        result = self.sync(1, SOURCE, True)
        self.assertEqual(set(result["items"][0]), {"message", "severity", "range"})
        workspace = self.request("workspace/diagnostic", {"previousResultIds": []})
        self.assertEqual(workspace["items"][0]["items"], result["items"])
        self.request("textDocument/codeAction", {}, -32601)
        self.sync(2, SOURCE.replace('@id("app.main") ', ""))
        self.assertFalse(self.lint(2)["complete"])
        self.assertFalse(self.delta(2, 1)["passed"])
        self.stop()

    def test_default_and_original_compiler_actions(self):
        self.start(enabled=False)
        self.assertEqual(self.sync(1, SOURCE, True), [])
        self.lint(1, -32601)
        self.delta(1, 0, -32601)
        self.stop()
        self.start()
        # A compiler error still uses the original checked action provider.
        bad = 'module advice;\n@id("app.main") fn main()->i64 { 1i64 }\n'
        rows = self.sync(1, bad, True)
        error = next(row for row in rows if row["code"] == "SPX-P003")
        self.assertTrue(
            self.request("textDocument/codeAction", action_params(URI, error))
        )
        self.stop()

    def test_lines_budget_and_identical_edit(self):
        import wire

        self.start()
        (diagnostic,) = self.sync(1, SOURCE, True)
        method = "semaprax/lintLines"
        params = dict(textDocument=dict(uri=URI, version=1))
        listing = self.request(method, params)
        start = SOURCE.index("_hint +")
        self.assertEqual(
            listing,
            dict(
                version=1,
                compilerWarnings=0,
                incomplete=0,
                items=[[start, start + 5, "underscore read"]],
            ),
        )
        budget = len(wire.compact(listing))
        self.assertEqual(self.request(method, dict(params, maxBytes=budget)), listing)
        self.request(method, dict(params, maxBytes=budget - 1), -32803)
        self.request(method, dict(params, maxBytes=True), -32602)
        (newer,) = self.sync(2, SOURCE)
        self.assertNotEqual(diagnostic["data"]["lintEpoch"], newer["data"]["lintEpoch"])
        self.assertEqual(
            self.request("textDocument/codeAction", action_params(URI, diagnostic)), []
        )
        self.request(method, params, -32801)
        self.assertTrue(self.delta(2, 1)["passed"])
        self.stop()


class Lifetime(unittest.TestCase):
    def test_reuse_only_on_identical_synchronized_successes(self):
        from unittest.mock import Mock, patch
        from session import Server
        from projection import digest

        worker = Mock()
        worker.check.return_value = []
        server = Server(worker, lint_review=True)
        server.initialize({"capabilities": {}})
        server.phase = "ready"

        def sync(version, text=SOURCE, opening=False):
            td = dict(uri=URI, version=version)
            if opening:
                return server.sync(
                    "textDocument/didOpen", dict(textDocument={**td, "text": text})
                )
            return server.sync(
                "textDocument/didChange",
                dict(textDocument=td, contentChanges=[{"text": text}]),
            )

        report = dict(
            schema="semaprax.lint-review.v1",
            authority="none",
            source=digest(SOURCE.encode()),
            complete=True,
            functions=[],
            findings=[],
            compiler_warnings=0,
            total=0,
        )
        with patch(
            "lint_support.lint_evidence.analyze", return_value=(report, [])
        ) as check:
            sync(1, opening=True)
            sync(2)
            for i, op in enumerate(("lintReview", "lintLines", "lintDelta")):
                args = dict(textDocument=dict(uri=URI, version=2))
                if op == "lintDelta":
                    args["previousVersion"] = 1
                self.assertIn(
                    "result",
                    server.dispatch(dict(id=i, method="semaprax/" + op, params=args)),
                )
            self.assertEqual(worker.check.call_count, 2)
            check.assert_called_once()
            server.sync(
                "textDocument/didSave", dict(textDocument=dict(uri=URI), text="drift")
            )
            sync(3)
            self.assertEqual(check.call_count, 2)
            server.sync("textDocument/didClose", dict(textDocument=dict(uri=URI)))
            sync(3, opening=True)
            self.assertEqual(check.call_count, 3)
            check.return_value = (None, [])
            sync(4, SOURCE + " ")
            sync(5, SOURCE + " ")
            self.assertEqual(check.call_count, 5)

    def test_lint_only_profile_negotiation_and_dispatch(self):
        from unittest.mock import Mock
        from session import Server

        args = dict(
            capabilities={"textDocument": {"diagnostic": {}}},
            initializationOptions={"semapraxDiagnosticProfile": "lint"},
        )
        for active, caps in (
            (False, args["capabilities"]),
            (True, {}),
            (
                True,
                {
                    **args["capabilities"],
                    "workspace": {"workspaceEdit": {"documentChanges": True}},
                },
            ),
        ):
            with self.assertRaises(ValueError):
                Server(Mock(), lint_review=active).initialize(
                    {**args, "capabilities": caps}
                )
        server = Server(Mock(), lint_review=True)
        result = server.initialize(args)
        self.assertEqual(
            set(result["capabilities"]),
            {
                "positionEncoding",
                "diagnosticProvider",
                "textDocumentSync",
                "experimental",
            },
        )
        server.dispatch(dict(method="initialized"))
        for method in (
            "workspace/symbol",
            "textDocument/hover",
            "textDocument/codeAction",
            "textDocument/formatting",
        ):
            self.assertEqual(
                server.dispatch(dict(id=1, method=method, params={}))["error"]["code"],
                -32601,
            )
        self.assertEqual(
            server.dispatch(
                dict(
                    id=2,
                    method="workspace/diagnostic",
                    params={"previousResultIds": []},
                )
            )[0]["result"]["items"],
            [],
        )
