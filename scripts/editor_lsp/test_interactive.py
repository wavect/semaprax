"""Live LSP tests for delayed standalone diagnostics and synchronous barriers."""

import os
from pathlib import Path
import tempfile
import unittest

from test_live import Client, action_params
from test_lint_session import SOURCE, URI


@unittest.skipUnless(os.environ.get("SPX"), "trusted local compiler required")
class Interactive(unittest.TestCase):
    def start(self, pull=False, delay=600, encoding="utf-16"):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        flags = ["--resident-lint", "--prewarm"]
        if delay:
            flags += ["--debounce-ms", str(delay)]
        self.client = Client(os.environ["SPX"], self.root, project_flags=flags)
        self.addCleanup(self.client.close)
        self.seq = 0
        self.pull = pull
        caps = {
            "general": {"positionEncodings": [encoding]},
            "workspace": {"workspaceEdit": {"documentChanges": True}},
        }
        if pull:
            caps["textDocument"] = {"diagnostic": {}}
        reply = self.ask("initialize", dict(capabilities=caps))
        self.assertEqual(reply["capabilities"]["positionEncoding"], encoding)
        self.client.send("initialized", {})
        self.open(URI)

    def open(self, uri):
        self.client.send(
            "textDocument/didOpen",
            dict(
                textDocument=dict(
                    uri=uri, version=1, text=SOURCE, languageId="semaprax"
                )
            ),
        )
        if not self.pull:
            return self.publication(uri, 1)

    def publication(self, uri, version):
        msg = self.client.receive()
        self.assertEqual(msg.get("method"), "textDocument/publishDiagnostics", msg)
        p = msg["params"]
        self.assertEqual((p["uri"], p.get("version")), (uri, version))
        return p["diagnostics"]

    def ask(self, method, params, error=None):
        self.seq += 1
        self.client.send(method, params, self.seq)
        msg = self.client.receive()
        self.assertEqual(msg.get("id"), self.seq, msg)
        if error is not None:
            self.assertEqual(msg["error"]["code"], error)
        else:
            self.assertIn("result", msg)
            return msg["result"]

    def change(self, version, value, uri=URI):
        self.client.send(
            "textDocument/didChange",
            dict(
                textDocument=dict(uri=uri, version=version),
                contentChanges=[dict(text=value)] if type(value) is str else value,
            ),
        )

    def stop(self):
        self.ask("shutdown", None)
        self.client.send("exit")
        self.assertEqual(self.client.proc.wait(timeout=10), 0)
        self.assertEqual(self.client.proc.stderr.read(), b"")
        self.assertEqual(list(self.root.iterdir()), [])

    def delta(self, v, previous, error=None):
        return self.ask(
            "semaprax/lintDelta",
            dict(textDocument=dict(uri=URI, version=v), previousVersion=previous),
            error,
        )

    def test_idle_deadline_and_unpublished_invalid_version(self):
        self.start(delay=120)
        self.change(2, "module broken;")
        self.change(3, SOURCE.replace("_hint", "_next"))
        self.change(2, "stale")
        (row,) = self.publication(URI, 3)
        self.assertEqual(row["code"], "SPX-LINT002")
        self.assertFalse(self.delta(3, 1)["passed"])
        self.delta(3, 2, -32801)
        self.stop()

    def test_ranges_apply_to_latest_queued_bytes_and_pull_forces_check(self):
        for encoding, width in [("utf-16", 2), ("utf-8", 4), ("utf-32", 1)]:
            with self.subTest(encoding=encoding):
                self.start(pull=True, encoding=encoding)
                self.change(2, "//🐝\n" + SOURCE)

                def point(n):
                    return dict(line=0, character=n)

                self.change(
                    3,
                    [
                        dict(
                            range=dict(start=point(2), end=point(2 + width)),
                            rangeLength=width,
                            text="new",
                        )
                    ],
                )
                self.change(
                    4,
                    [
                        dict(
                            range=dict(start=point(2), end=point(5)),
                            rangeLength=3,
                            text="done",
                        )
                    ],
                )
                report = self.ask(
                    "textDocument/diagnostic",
                    dict(textDocument=dict(uri=URI, version=4)),
                )
                (row,) = report["items"]
                import projection

                self.assertEqual(
                    row["data"]["source"],
                    projection.digest(("//done\n" + SOURCE).encode()),
                )
                self.assertEqual(self.delta(4, 1)["counts"]["retained"], 1)
                self.stop()

    def test_cross_document_save_close_and_shutdown(self):
        self.start(delay=1000)
        peer = "untitled:other"
        self.open(peer)
        self.change(2, "bad", peer)
        candidate = SOURCE.replace("_hint", "hint")
        self.change(2, candidate)
        self.client.send(
            "textDocument/didSave", dict(textDocument=dict(uri=URI), text=candidate)
        )
        self.assertEqual(self.publication(URI, 2), [])
        self.client.send("textDocument/didClose", dict(textDocument=dict(uri=peer)))
        self.assertEqual(self.publication(peer, None), [])
        self.open(peer)
        self.change(3, "bad")
        self.stop()

    def test_invalid_ranges_cancel_and_require_a_new_base(self):
        self.start()
        self.change(2, SOURCE)
        invalid = dict(line=99, character=0)
        self.change(3, [dict(range=dict(start=invalid, end=invalid), text="x")])
        self.assertEqual(self.client.receive()["method"], "window/logMessage")
        self.client.expect_clear(URI)
        self.delta(3, 1, -32801)
        self.change(4, SOURCE)
        self.change(5, SOURCE.replace("_hint", "hint"))
        self.client.send(
            "textDocument/didSave", dict(textDocument=dict(uri=URI), text=SOURCE)
        )
        self.assertEqual(self.client.receive()["method"], "window/logMessage")
        self.change(6, SOURCE)
        self.client.send("textDocument/didSave", dict(textDocument=dict(uri=URI)))
        self.publication(URI, 6)
        self.delta(6, 1, -32803)
        self.stop()

    def test_code_action_flushes_before_revalidating_the_selection(self):
        self.start()
        (diagnostic,) = self.open("untitled:second")
        self.change(2, SOURCE, "untitled:second")
        self.client.send(
            "textDocument/codeAction", action_params("untitled:second", diagnostic), 55
        )
        self.publication("untitled:second", 2)
        self.assertEqual(self.client.receive(), dict(id=55, jsonrpc="2.0", result=[]))
        self.stop()

    def test_immediate_resident_retains_each_error_and_recovers(self):
        self.start(delay=None)
        self.change(2, SOURCE.replace("_hint +", "missing +"))
        self.change(3, SOURCE)
        self.assertEqual(self.publication(URI, 2)[0]["code"], "SPX-T202")
        self.assertEqual(self.publication(URI, 3)[0]["code"], "SPX-LINT002")
        self.delta(3, 1, -32803)
        self.stop()
