"""Group state transitions, transport suppression and independent documents."""

import os
import tempfile
import unittest
from unittest.mock import Mock

from session import Server
from worker import Worker


class GroupTests(unittest.TestCase):
    def setUp(self):
        self.worker = Mock(closed=False)
        self.worker.modules.return_value = None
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

    def test_independent_and_suppressed(self):
        self.init(["mem:p", "mem:c"])

        def send(uri, method="didOpen", version=1, **rest):
            return self.server.sync(
                "textDocument/" + method,
                {"textDocument": {"uri": uri, "text": uri, "version": version}, **rest},
            )

        self.assertEqual(len(send("mem:c")), 1)
        self.assertEqual(len(send("mem:p")), 2)
        self.worker.modules.assert_called_once_with([b"mem:p", b"mem:c"])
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
        self.assertEqual(self.worker.modules.call_count, 2)
        self.assertEqual(len(send("mem:p", "didClose")), 1)
        self.assertEqual(len(send("mem:p")), 2)
        self.assertEqual(self.worker.modules.call_count, 3)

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
