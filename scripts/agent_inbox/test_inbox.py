"""Independent-client, recovery and hostile-state checks for the local inbox."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import inbox

HERE = Path(__file__).resolve().parent
TOOL = HERE / "inbox.py"
PRELUDE = "import os, sys; sys.path.insert(0, sys.argv[1]); import inbox\n"
WRITER = (
    PRELUDE
    + """
store = inbox.Store(sys.argv[2])
for n in range(6):
    store.send(sys.argv[3], "owner", f"k{n}", f"finding {n}")
store.send("shared", "owner", "same", "one finding")
"""
)
CRASH = (
    PRELUDE
    + """
mode, write, replace = sys.argv[3], os.write, os.replace
def crash_write(fd, data):
    write(fd, data[:len(data) // 2])
    os._exit(9)
def crash_replace(*args, **kwargs):
    if mode == "after":
        replace(*args, **kwargs)
    os._exit(9)
if mode == "partial":
    os.write = crash_write
else:
    os.replace = crash_replace
inbox.Store(sys.argv[2]).send("a", "b", "crash", "survives retry")
"""
)


class InboxTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.base = Path(temporary.name).resolve()
        self.root = self.base / "store"
        self.root.mkdir(mode=0o700)
        self.store = inbox.Store(str(self.root))
        self.store.init()
        self.state = self.root / inbox.STATE

    def refuses(self, code, call, *args):
        with self.assertRaises(inbox.InboxError) as caught:
            call(*args)
        self.assertEqual(caught.exception.code, code)

    def cli(self, *args, body=b"", json_view=True):
        view = ["--json"] if json_view else []
        return subprocess.run(
            [sys.executable, "-IB", str(TOOL), "--store", str(self.root), *view, *args],
            input=body,
            capture_output=True,
            timeout=60,
        )

    def ok(self, *args, body=b""):
        done = self.cli(*args, body=body)
        self.assertEqual(done.returncode, 0, done.stderr)
        return json.loads(done.stdout)

    def script(self, source, *args):
        return subprocess.Popen(
            [sys.executable, "-IBc", source, str(HERE), str(self.root), *args]
        )

    def test_two_clients_restart_peek_ack_and_reply(self):
        sent = self.ok(
            "send", "--from", "a", "--to", "b", "--key", "k", body=b"finding"
        )["message"]
        target = ("--inbox", "b", "--id", sent["id"])
        before = self.state.read_bytes()
        for _ in range(2):
            self.assertEqual(self.ok("peek", *target)["untrusted_body"], "finding")
        self.assertEqual(self.state.read_bytes(), before)
        self.assertEqual(len(self.ok("list", "--inbox", "b")["messages"]), 1)
        answer = self.ok("reply", *target, "--key", "r", body=b"fixed")["message"]
        self.assertEqual(
            (answer["to"], answer["reply_to"], answer["thread"]),
            ("a", sent["id"], sent["id"]),
        )
        self.assertTrue(self.ok("ack", *target)["message"]["ack"])
        self.assertTrue(self.ok("ack", *target)["message"]["ack"])
        self.assertEqual(self.ok("list", "--inbox", "b")["messages"], [])
        self.assertEqual(
            self.ok("list", "--inbox", "a")["messages"][0]["id"], answer["id"]
        )
        self.assertEqual(
            [m["seq"] for m in self.ok("thread", *target)["messages"]], [1, 2]
        )
        self.refuses("missing", self.store.ack, "b", answer["id"])
        self.refuses("missing", self.store.peek, "c", sent["id"])

    def test_duplicates_bind_payload_destination_and_parent(self):
        first = self.store.send("a", "b", "k", "body")
        again = self.store.send("a", "b", "k", "body")
        self.assertTrue(again["duplicate"])
        self.assertEqual(again["message"], first["message"])
        self.refuses("conflict", self.store.send, "a", "b", "k", "changed")
        self.refuses("conflict", self.store.send, "a", "c", "k", "body")
        self.store.send("b", "a", "k", "body")
        self.refuses("conflict", self.store.reply, "b", first["message"]["id"], "k", "body")
        self.assertEqual(len(self.store.unread("b")["messages"]), 1)

    def test_concurrent_processes_lose_nothing(self):
        writers = [self.script(WRITER, f"w{n}") for n in range(4)]
        self.assertEqual([w.wait(timeout=60) for w in writers], [0] * 4)
        found = self.store.unread("owner", limit=100)["messages"]
        self.assertEqual([m["seq"] for m in found], list(range(1, 26)))
        self.assertEqual(
            {(m["from"], m["key"]) for m in found},
            {(f"w{w}", f"k{n}") for w in range(4) for n in range(6)}
            | {("shared", "same")},
        )

    def test_interrupted_commits_recover_by_exact_retry(self):
        for mode, committed in (("partial", False), ("before", False), ("after", True)):
            with self.subTest(mode=mode):
                self.root = self.base / mode
                self.root.mkdir(mode=0o700)
                store = inbox.Store(str(self.root))
                store.init()
                store.send("a", "b", "earlier", "still unread")
                self.assertEqual(self.script(CRASH, mode).wait(timeout=60), 9)
                self.assertEqual((self.root / inbox.TEMP).exists(), not committed)
                self.assertEqual(
                    len(store.unread("b")["messages"]), 2 if committed else 1
                )
                retry = store.send("a", "b", "crash", "survives retry")
                self.assertEqual(retry["duplicate"], committed)
                self.assertEqual(
                    [m["key"] for m in store.unread("b")["messages"]],
                    ["earlier", "crash"],
                )
                self.assertFalse((self.root / inbox.TEMP).exists())

    def test_commit_order_ignores_equal_and_reversed_clocks(self):
        times = iter([5_000_000, 5_000_000, 1_000_000])
        store = inbox.Store(str(self.root), clock=lambda: next(times))
        for key in ("z", "y", "x"):
            store.send("a", "b", key, key)
        page = store.unread("b", limit=2)
        self.assertEqual([m["key"] for m in page["messages"]], ["z", "y"])
        store.ack("b", page["messages"][0]["id"])
        rest = store.unread("b", limit=2, after=page["next_after"])
        self.assertEqual([m["key"] for m in rest["messages"]], ["x"])
        self.assertIsNone(rest["next_after"])

    def test_malformed_state_is_refused_unchanged(self):
        self.store.send("a", "b", "k", "body")
        good = self.state.read_bytes()
        cases = (
            b"",
            good[:-5],
            good + b"\n",
            good.replace(b'"body":"body"', b'"body":"evil"'),
            good.replace(b'"ack":false,"body":"body"', b'"ack":false,"body":null'),
            good.replace(b'"seq":1', b'"seq":2'),
            b"[" * 100_000,
        )
        for raw in cases:
            with self.subTest(raw=raw[:40]):
                self.assertNotEqual(raw, good)
                self.state.write_bytes(raw)
                self.refuses("malformed", self.store.unread, "b")
                self.refuses("malformed", self.store.send, "a", "b", "n", "new")
                self.assertEqual(self.state.read_bytes(), raw)
        self.state.unlink()
        self.refuses("missing", self.store.send, "a", "b", "n", "new")
        self.assertFalse(self.state.exists())

    def test_unauthorized_paths(self):
        link = self.base / "link"
        link.symlink_to(self.base, target_is_directory=True)
        for path in (
            "store",
            f"{self.base}/../{self.base.name}/store",
            f"{self.root}/",
            str(link / "store"),
            str(self.base / "absent"),
        ):
            with self.subTest(path=path):
                self.refuses("unauthorized", inbox.Store(path).unread, "b")
        self.root.chmod(0o750)
        self.refuses("unauthorized", self.store.unread, "b")
        self.root.chmod(0o700)
        with patch.object(inbox.os, "geteuid", return_value=os.geteuid() + 1):
            self.refuses("unauthorized", self.store.unread, "b")
        outside = self.base / "outside"
        os.link(self.state, outside)
        self.refuses("unauthorized", self.store.unread, "b")
        self.state.unlink()
        self.state.symlink_to(outside)
        original = outside.read_bytes()
        self.refuses("unauthorized", self.store.send, "a", "b", "k", "body")
        self.assertEqual(outside.read_bytes(), original)
        self.refuses("exists", self.store.init)

    def test_abandoned_temporary_symlink_is_not_followed(self):
        outside = self.base / "outside"
        outside.write_bytes(b"keep")
        (self.root / inbox.TEMP).symlink_to(outside)
        self.store.send("a", "b", "k", "body")
        self.assertEqual(outside.read_bytes(), b"keep")
        self.assertFalse(self.state.is_symlink())

    def test_retention_never_drops_unread_or_forgets_keys(self):
        old = self.store.send("a", "b", "old", "x" * 1000)["message"]
        self.store.send("a", "b", "unread", "y" * 1000)
        with patch.object(inbox, "MAX_STATE", self.state.stat().st_size + 600):
            before = self.state.read_bytes()
            self.refuses("full", self.store.send, "a", "b", "new", "z" * 1000)
            self.assertEqual(self.state.read_bytes(), before)
            self.assertEqual(self.store.prune("b", 0), {"pruned": 0})
            self.store.ack("b", old["id"])
            self.assertEqual(self.store.prune("b", 1), {"pruned": 0})
            self.assertEqual(self.store.prune("b", 0), {"pruned": 1})
            self.store.send("a", "b", "new", "z" * 1000)
        self.assertEqual(
            [m["key"] for m in self.store.unread("b")["messages"]], ["unread", "new"]
        )
        self.assertIsNone(self.store.peek("b", old["id"])["untrusted_body"])
        self.assertTrue(self.store.send("a", "b", "old", "x" * 1000)["duplicate"])
        self.refuses("conflict", self.store.send, "a", "b", "old", "other")
        with patch.object(inbox, "MAX_RECORDS", 3):
            self.refuses("full", self.store.send, "a", "b", "fourth", "body")

    def test_input_bounds_and_lock_timeout(self):
        self.store.send("a", "b", "max", "x" * inbox.MAX_BODY)
        for body in ("", "x" * (inbox.MAX_BODY + 1), "\ud800"):
            self.refuses("invalid", self.store.send, "a", "b", "bad", body)
        self.refuses("invalid", self.store.send, "../a", "b", "k", "body")
        self.refuses("invalid", self.store.unread, "b", inbox.MAX_PAGE + 1)
        with self.store._open(write=True), patch.object(inbox, "LOCK_SECONDS", 0):
            self.refuses("busy", self.store.send, "a", "b", "busy", "body")

    def test_human_view_escapes_untrusted_body(self):
        body = "$(touch x)\n\x1b[2J\u202e\\n"
        sent = self.store.send("a", "b", "k", body)["message"]
        target = ("--inbox", "b", "--id", sent["id"])
        shown = self.cli("peek", *target, json_view=False)
        self.assertEqual(shown.returncode, 0, shown.stderr)
        self.assertNotIn(b"\x1b", shown.stdout)
        self.assertIn(
            b"  | $(touch x)\n  | \\x1b[2J\\u202e\\\\n\n", shown.stdout
        )
        self.assertEqual(self.ok("peek", *target)["untrusted_body"], body)
        failed = self.cli("peek", "--inbox", "c", "--id", sent["id"])
        self.assertEqual((failed.returncode, failed.stdout), (2, b""))
        self.assertEqual(json.loads(failed.stderr)["error"], "missing")


if __name__ == "__main__":
    unittest.main()
