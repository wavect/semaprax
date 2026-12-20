"""Lifecycle, isolation and refusal controls that require no installed compiler."""

from io import BytesIO
from unittest import TestCase
from unittest.mock import Mock

from session import Server, serve
from wire import frame


def message(method, params=None, **extra):
    return dict(jsonrpc="2.0", method=method, params=params, **extra)


class ProtocolTests(TestCase):
    def setUp(self):
        self.worker = Mock(closed=False)
        self.worker.check.return_value = []
        self.server = Server(self.worker)

    def call(self, method, params=None, **extra):
        return self.server.dispatch(message(method, params, **extra))

    def initialize(self):
        caps = self.call("initialize", {"capabilities": {}}, id=1)["result"][
            "capabilities"
        ]
        self.assertEqual(caps["positionEncoding"], "utf-16")
        self.assertFalse(caps["codeActionProvider"])
        self.assertFalse(caps["renameProvider"])
        self.call("initialized", {})

    def doc(self, op, uri="file:///absent.spx", **fields):
        changes = fields.pop("contentChanges", None)
        return self.call(
            "textDocument/" + op,
            dict(textDocument=dict(uri=uri, **fields), contentChanges=changes),
        )

    def test_requests_respect_lifecycle_and_advertised_features(self):
        self.assertEqual(self.call("shutdown", id="q")["error"]["code"], -32002)
        self.initialize()
        self.assertEqual(self.call("initialize", {}, id=2)["error"]["code"], -32600)
        for method in (
            "workspace/executeCommand",
            "textDocument/codeAction",
            "textDocument/rename",
        ):
            self.assertEqual(self.call(method, {}, id=3)["error"]["code"], -32601)
        self.assertIsNone(self.call("unknown", {}))
        self.assertEqual(self.call("shutdown", id=4)["result"], None)
        self.worker.close.assert_called_once()
        self.doc("didOpen", version=2, text="ignored")
        self.worker.check.assert_not_called()
        self.assertEqual(
            self.call("textDocument/hover", {}, id=5)["error"]["code"], -32600
        )

    def test_full_recovery_and_isolated_opaque_identifiers(self):
        self.initialize()
        self.doc("didOpen", version=1, text="x")
        self.doc("didOpen", "untitled:other", version=1, text="y")
        with self.assertRaises(ValueError):
            self.doc(
                "didChange",
                version=2,
                contentChanges=[{"text": "corrupt"}, {"text": "bad", "range": {}}],
            )
        doc = self.server.docs["file:///absent.spx"]
        self.assertTrue(doc.blocked)
        self.assertEqual(doc.source, b"x")
        self.assertIsNone(
            self.doc("didChange", version=2, contentChanges=[{"text": "old"}])
        )
        self.doc("didChange", version=3, contentChanges=[{"text": "restored"}])
        self.assertEqual(self.server.docs["file:///absent.spx"].source, b"restored")
        self.assertEqual(self.server.docs["untitled:other"].source, b"y")
        stale = self.call(
            "textDocument/didSave",
            {"textDocument": {"uri": "untitled:other"}, "text": "not y"},
        )
        self.assertEqual(stale["method"], "window/logMessage")
        self.assertTrue(self.server.docs["untitled:other"].blocked)
        self.assertEqual(
            self.doc("didClose", "untitled:other")["params"]["diagnostics"], []
        )
        self.assertEqual(self.worker.check.call_count, 3)

    def test_bounds_and_wrong_versions(self):
        self.initialize()
        for version in (True, 2**31, -(2**31) - 1, "1"):
            with self.assertRaises(ValueError):
                self.doc("didOpen", version=version, text="")
        with self.assertRaises(ValueError):
            self.doc("didOpen", version=1, text="é" * 131073)
        for i in range(16):
            self.doc("didOpen", f"untitled:{i}", version=i, text="a")
        with self.assertRaises(ValueError):
            self.doc("didOpen", version=17, text="extra")
        self.assertEqual(self.worker.check.call_count, 16)

    def test_truncated_and_premature_exit_reap_worker(self):
        for packet in (
            b"",
            frame(message("exit")),
            frame(message("initialize", {}, id=1))[:-1],
        ):
            worker = Mock()
            if packet and packet[-1:] != b"}":
                with self.assertRaises(ValueError):
                    serve(worker, BytesIO(packet), BytesIO())
            else:
                self.assertEqual(serve(worker, BytesIO(packet), BytesIO()), 1)
            worker.abort.assert_called_once()
