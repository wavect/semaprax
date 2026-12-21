"""Group state transitions, transport suppression and independent documents."""

import os
import tempfile
import unittest
from unittest.mock import Mock, patch

from session import Server
from worker import Worker


class GroupTests(unittest.TestCase):
    def setUp(self):
        self.worker = Mock(closed=False)
        self.worker.review.return_value = (None, [])
        self.worker.check.return_value = []
        self.server = Server(self.worker)

    def init(self, members):
        self.server.initialize({"initializationOptions": {"semapraxModules": members}})

    def test_strict_uri_membership(self):
        for bad in (
            None,
            {},
            "a:b",
            ["a:b"],
            ["a:b", "a:b"],
            ["x:a", "no"],
            ["a:b", True],
            ["a:b", "z:\n"],
            ["x:" + str(i) for i in range(17)],
        ):
            with self.assertRaises(ValueError):
                self.init(bad)
            self.assertEqual(self.server.phase, "start")
        members = ["untitled:a", "file:///b"]
        self.init(members)
        members.reverse()
        self.assertEqual(self.server.group.members, tuple(reversed(members)))

    def test_diagnostic_index_is_shared_per_buffer_and_replaced_on_edit(self):
        import group
        from positions import Index

        self.init(["mem:p", "mem:c"])
        self.worker.review.return_value = (
            None,
            [
                dict(doc=1, start=4, end=5, message=f"problem {i}", code="SPX-P001")
                for i in range(16)
            ],
        )
        self.server.sync(
            "textDocument/didOpen",
            {"textDocument": dict(uri="mem:p", version=1, text="😀a")},
        )
        with patch.object(group, "Index", wraps=Index) as build:
            updates = self.server.sync(
                "textDocument/didOpen",
                {"textDocument": dict(uri="mem:c", version=1, text="😀a")},
            )
            rows = updates[-1]["params"]["diagnostics"][:-1]
            self.assertEqual(
                [r["message"] for r in rows], [f"problem {i}" for i in range(16)]
            )
            self.assertEqual(rows[0]["range"]["start"]["character"], 2)
            self.assertEqual(
                self.server.group.refresh(self.server.docs, self.worker), []
            )
            self.assertEqual(build.call_count, 1)
            changed = self.server.sync(
                "textDocument/didChange",
                {
                    "textDocument": dict(uri="mem:c", version=2),
                    "contentChanges": [{"text": "abcde"}],
                },
            )
            self.assertEqual(
                changed[-1]["params"]["diagnostics"][0]["range"]["start"]["character"],
                4,
            )
            self.assertEqual(build.call_count, 2)

    def test_independent_and_suppressed(self):
        self.init(["mem:p", "mem:c"])

        def send(uri, method="didOpen", version=1, **rest):
            return self.server.sync(
                "textDocument/" + method,
                {"textDocument": {"uri": uri, "text": uri, "version": version}, **rest},
            )

        self.assertEqual(len(send("mem:c")), 1)
        self.assertEqual(len(send("mem:p")), 2)
        self.worker.review.assert_called_once_with([b"mem:p", b"mem:c"])
        self.assertEqual(send("mem:unrelated")["params"]["diagnostics"], [])
        self.worker.check.assert_called_once_with(b"mem:unrelated")
        self.assertIsNone(send("mem:p", "didChange", 1, contentChanges=[]))
        self.assertIsNone(send("mem:p", "didSave", text="mem:p"))
        update = send("mem:p", "didChange", 2, contentChanges=[{"text": "new"}])
        self.assertEqual([x["params"]["uri"] for x in update], ["mem:p"])
        mismatch = send("mem:p", "didSave", text="other")
        self.assertEqual(mismatch[0]["method"], "window/logMessage")
        self.assertEqual(
            [x["params"]["diagnostics"][0]["code"] for x in mismatch[1:]],
            ["modules-incomplete"] * 2,
        )
        self.assertEqual(self.worker.review.call_count, 2)
        self.assertEqual(len(send("mem:p", "didClose")), 1)
        self.assertEqual(len(send("mem:p")), 2)
        self.assertEqual(self.worker.review.call_count, 3)

    def test_explicit_review_diagnostics_and_peer_recovery(self):
        for encoding, col in [("utf-16", 3), ("utf-8", 5)]:
            srv = Server(self.worker)
            srv.initialize(
                {
                    "capabilities": {"general": {"positionEncodings": [encoding]}},
                    "initializationOptions": {
                        "semapraxModules": ["mem:a", "mem:b"],
                        "semapraxModuleProfile": "review",
                    },
                }
            )
            self.assertFalse(self.worker.direct_only)
            self.worker.review.return_value = (
                None,
                [
                    dict(
                        doc=1,
                        code="SPX-P001",
                        message="Unexpected token",
                        start=5,
                        end=6,
                    )
                ],
            )

            def doc(uri, version):
                return {"uri": uri, "version": version, "text": "🌿 ?"}

            srv.sync("textDocument/didOpen", {"textDocument": doc("mem:b", 7)})
            result = srv.sync("textDocument/didOpen", {"textDocument": doc("mem:a", 1)})
            self.assertEqual([x["params"]["uri"] for x in result], ["mem:a", "mem:b"])
            self.assertEqual([len(x["params"]["diagnostics"]) for x in result], [1, 2])
            primary = result[1]["params"]["diagnostics"][0]
            self.assertEqual(primary["code"], "SPX-P001")
            self.assertEqual(
                primary["range"],
                {
                    "start": {"line": 0, "character": col},
                    "end": {"line": 0, "character": col + 1},
                },
            )
            self.assertEqual(result[1]["params"]["version"], 7)
            self.worker.review.return_value = (
                None,
                [
                    dict(
                        doc=None,
                        code="SPX-G170",
                        message="Invalid group",
                        start=None,
                        end=None,
                    )
                ],
            )
            result = srv.sync(
                "textDocument/didChange",
                {
                    "textDocument": doc("mem:b", 8),
                    "contentChanges": [{"text": "module b;"}],
                },
            )
            for update in result:
                rows = update["params"]["diagnostics"]
                self.assertEqual(len(rows), 1)
                self.assertEqual(rows[0]["code"], "modules-unavailable")
                self.assertIn("SPX-G170", rows[0]["message"])
            self.worker.review.return_value = ({}, [])
            result = srv.sync(
                "textDocument/didChange",
                {
                    "textDocument": doc("mem:a", 2),
                    "contentChanges": [{"text": "module a;"}],
                },
            )
            self.assertEqual([x["params"]["diagnostics"] for x in result], [[], []])

    def test_invalid_module_profile(self):
        with self.assertRaises(ValueError):
            self.server.initialize(
                {
                    "initializationOptions": {
                        "semapraxModules": ["mem:a", "mem:b"],
                        "semapraxModuleProfile": "invalid",
                    }
                }
            )

    @unittest.skipUnless(os.environ.get("SPX"), "SPX required")
    def test_session_rotation_by_members_and_encoded_refusal(self):
        with tempfile.TemporaryDirectory() as root:
            worker = Worker(os.environ["SPX"], root)
            try:
                self.assertIsNone(worker.modules([b"\x00" * (1 << 17)] * 2))
                self.assertIsNone(worker.proc)
                for _ in range(8):
                    self.assertIsNone(worker.modules([b"module ?"] * 16))
                previous = worker.proc
                self.assertEqual(worker.items, 128)
                self.assertIsNone(worker.modules([b"module ?"] * 2))
                self.assertIsNot(worker.proc, previous)
                self.assertEqual(worker.items, 2)
                worker.close()
            finally:
                worker.abort()
