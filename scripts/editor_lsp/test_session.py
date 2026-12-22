"""Lifecycle, isolation and refusal controls that require no installed compiler."""

from io import BytesIO
from unittest import TestCase
from unittest.mock import Mock, patch

from positions import Index
from session import Server, serve
from wire import decode, frame, read


def message(method, params=None, **extra):
    return dict(jsonrpc="2.0", method=method, params=params, **extra)


def read_response(stream):
    length = int(stream.readline().split(b":")[1])
    if stream.readline() != b"\r\n":
        raise ValueError("invalid test response header")
    return decode(stream.read(length))


class ProtocolTests(TestCase):
    def test_refused_initialize_leaves_retry_equivalent_to_fresh_session(self):
        invalid = {
            "capabilities": {
                "general": {"positionEncodings": ["utf-8"]},
                "textDocument": {
                    "hover": {"contentFormat": ["markdown"]},
                    "diagnostic": False,
                },
                "workspace": {"workspaceEdit": {"documentChanges": True}},
            },
            "initializationOptions": {
                "semapraxModules": ["mem:a", "mem:b"],
                "semapraxSparseTokenEdits": True,
            },
        }
        self.worker.direct_only = False
        before = vars(self.server).copy()
        with self.assertRaises(ValueError):
            self.server.initialize(invalid)
        self.assertEqual(vars(self.server), before)
        self.assertFalse(self.worker.direct_only)

        requests = [
            message("initialize", invalid, id=1),
            message("initialize", {}, id=2),
            message("initialized", {}),
            message("shutdown", {}, id=3),
            message("exit", {}),
        ]
        output = BytesIO()
        self.assertEqual(
            serve(self.worker, BytesIO(b"".join(map(frame, requests))), output), 0
        )
        output.seek(0)
        self.assertEqual(read_response(output)["error"]["code"], -32602)
        fresh = Server(Mock()).initialize({})
        self.assertEqual(
            read_response(output), {"jsonrpc": "2.0", "id": 2, "result": fresh}
        )
        self.assertFalse(self.worker.direct_only)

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

    def test_utf32_negotiation_preference_and_failed_initialize_retry(self):
        for offered, expected in (
            (["utf-32", "utf-8"], "utf-32"),
            (["future", "utf-8", "utf-32"], "utf-8"),
            (["future"], "utf-16"),
            ([], "utf-16"),
        ):
            server = Server(Mock())
            caps = server.initialize(
                {"capabilities": {"general": {"positionEncodings": offered}}}
            )
            self.assertEqual(caps["capabilities"]["positionEncoding"], expected)
        server = Server(Mock())
        with self.assertRaises(ValueError):
            server.initialize(
                {"capabilities": {"general": {"positionEncodings": ["utf-32", 7]}}}
            )
        self.assertEqual(
            server.initialize({})["capabilities"]["positionEncoding"], "utf-16"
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
        stale, clear = self.call(
            "textDocument/didSave",
            {"textDocument": {"uri": "untitled:other"}, "text": "not y"},
        )
        self.assertEqual(stale["method"], "window/logMessage")
        self.assertEqual(clear["method"], "textDocument/publishDiagnostics")
        self.assertEqual(clear["params"], dict(uri="untitled:other", diagnostics=[]))
        self.assertTrue(self.server.docs["untitled:other"].blocked)
        self.assertEqual(
            self.doc("didClose", "untitled:other")["params"]["diagnostics"], []
        )
        self.assertEqual(self.worker.check.call_count, 3)

    def test_blocked_diagnostics_on_immediate_and_debounced_connections(self):
        for delay in (None, 60000):
            for pull in (False, True):
                with self.subTest(delay=delay, pull=pull):
                    self.check_blocked_diagnostics(delay, pull)

    def check_blocked_diagnostics(self, delay, pull):
        uri, peer = "mem:edited", "mem:peer"
        caps = dict(textDocument=dict(diagnostic={})) if pull else {}
        split = dict(line=0, character=1)
        edit = dict(range=dict(start=split, end=split), text="x")

        def change(version, item):
            return message(
                "textDocument/didChange",
                dict(
                    textDocument=dict(uri=uri, version=version), contentChanges=[item]
                ),
            )

        def save(**fields):
            return message(
                "textDocument/didSave", dict(textDocument=dict(uri=uri), **fields)
            )

        requests = [
            message("initialize", dict(capabilities=caps), id=1),
            message("initialized", {}),
        ]
        for name in (uri, peer):
            requests.append(
                message(
                    "textDocument/didOpen",
                    dict(textDocument=dict(uri=name, version=1, text="😀")),
                )
            )
        requests += [
            change(1, edit),  # Stale, even though the range is malformed.
            change(2, edit),  # Splits the UTF-16 surrogate pair.
            change(3, edit),  # Already blocked. Only the warning repeats.
        ]
        if pull:
            requests.append(
                message(
                    "textDocument/diagnostic", dict(textDocument=dict(uri=uri)), id=2
                )
            )
        requests += [
            change(4, dict(text="recovered")),
            save(),
            change(5, dict(text="pending")),
            save(text="conflict"),
            change(6, dict(text="current")),
            save(),
        ]
        if pull:
            requests.append(
                message("workspace/diagnostic", dict(previousResultIds=[]), id=3)
            )
        requests += [message("shutdown", id=4), message("exit")]

        worker = Mock(closed=False)
        rows = [
            dict(
                severity="error", code="E", message="problem", location=None, help=None
            )
        ]
        worker.check.return_value = rows
        worker._check_review_indexed.side_effect = lambda src: (
            (rows, None, []),
            Index(src),
        )
        stream = BytesIO(b"".join(map(frame, requests)))
        output = BytesIO()
        # Use the same framed bytes without requiring a POSIX pipe or a sleep.
        with patch(
            "interactive.dispatch.Reader.read", side_effect=lambda _: read(stream)
        ):
            status = serve(
                worker, stream, output, resident_lint=bool(delay), debounce_ms=delay
            )
        self.assertEqual(status, 0)
        output.seek(0)

        def publication(name, version):
            packet = read_response(output)
            self.assertEqual(packet["method"], "textDocument/publishDiagnostics")
            params = packet["params"]
            if version is None:
                self.assertEqual(params, dict(uri=name, diagnostics=[]))
            else:
                self.assertEqual((params["uri"], params["version"]), (name, version))
                self.assertEqual(params["diagnostics"][0]["message"], "problem")

        self.assertEqual(read_response(output)["id"], 1)
        if not pull:
            publication(uri, 1)
            publication(peer, 1)
        self.assertEqual(read_response(output)["method"], "window/logMessage")
        if not pull:
            publication(uri, None)
        self.assertEqual(read_response(output)["method"], "window/logMessage")
        if pull:
            self.assertEqual(read_response(output)["error"]["code"], -32801)
        else:
            publication(uri, 4)
            if not delay:
                publication(uri, 5)
        self.assertEqual(read_response(output)["method"], "window/logMessage")
        if pull:
            items = read_response(output)["result"]["items"]
            self.assertEqual(
                [(i["uri"], i["version"]) for i in items], [(uri, 6), (peer, 1)]
            )
        else:
            publication(uri, None)
            publication(uri, 6)
        self.assertEqual(read_response(output)["id"], 4)
        self.assertEqual(output.read(), b"")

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
