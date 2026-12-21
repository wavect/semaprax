"""Timer and pipe controls for the optional coalescing editor loop."""

import os
import time
from unittest import TestCase
from unittest.mock import patch

from interactive import bursts
import wire


class Schedule(TestCase):
    def setUp(self):
        self.now = 10.0
        self.queue = bursts.Scheduler(125, clock=lambda: self.now)

    def test_deadlines_are_independent_and_ties_are_stable(self):
        q = self.queue
        self.assertIsNone(q.deadline())
        for uri in ("c", "a", "b"):
            q.put(uri, 1)
        self.now += 0.0625
        q.put("b", 2)
        self.assertEqual(q.deadline(), 10.125)
        self.assertEqual(q.drain(), [])
        self.now = 10.125
        self.assertEqual(q.drain(), [("a", 1), ("c", 1)])
        self.assertEqual(q.get("b"), 2)
        self.assertIsNone(q.get("a"))
        self.assertEqual(q.deadline(), 10.1875)
        self.assertEqual(q.drain(force=True), [("b", 2)])
        self.assertIsNone(q.deadline())

    def test_continuous_replacements_cannot_starve_analysis(self):
        q = self.queue
        q.put("active", 0)
        for version in range(1, 8):
            self.now += 0.0625
            self.assertFalse(q.drain())
            q.put("active", version)
        self.assertEqual(q.deadline(), 10.5)
        self.now = 10.5
        self.assertEqual(q.drain(), [("active", 7)])
        q.put("active", 8)
        self.assertEqual(q.deadline(), 10.625)
        self.assertFalse(q.drain())

    def test_capacity_replacement_and_cancellation(self):
        for invalid in (False, True, 0, -1, 1.5, None):
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                bursts.Scheduler(invalid)
        q = self.queue
        for n in range(16):
            q.put(str(n), n)
        with self.assertRaises(ValueError):
            q.put("overflow", 1)
        q.put("4", 77)
        self.assertEqual(q.get("4"), 77)
        q.cancel("4")
        q.cancel("4")
        q.put("new", 8)
        self.assertIsNone(q.get("4"))
        q.clear()
        self.now += 60
        self.assertIsNone(q.deadline())
        self.assertFalse(q.drain(force=True))


class Pipe(TestCase):
    def pipe(self, **opts):
        read_fd, write_fd = os.pipe()
        reader = os.fdopen(read_fd, "rb")
        writer = os.fdopen(write_fd, "wb", buffering=0)
        self.addCleanup(reader.close)
        self.addCleanup(writer.close)
        return bursts.Reader(reader, **opts), writer

    def test_idle_deadlines_during_header_and_unicode_body(self):
        reader, writer = self.pipe()
        obj = dict(jsonrpc="2.0", method="ping", params={"text": "🌿"})
        raw = wire.frame(obj)
        split = raw.index("🌿".encode()) + 2
        for part in (b"", raw[:12], raw[12:split]):
            writer.write(part)
            self.assertIs(reader.read(time.monotonic() + 0.01), bursts.TIMEOUT)
        writer.write(raw[split:])
        self.assertEqual(reader.read(time.monotonic() + 2), obj)
        writer.close()
        self.assertIsNone(reader.read(None))

    def test_read_ahead_and_ready_input_yield_to_deadlines(self):
        now = 0
        reader, writer = self.pipe(clock=lambda: now)
        first = dict(jsonrpc="2.0", method="first", id=1)
        second = dict(jsonrpc="2.0", method="next", id=2)
        writer.write(wire.frame(first) + wire.frame(second))
        writer.close()
        original = os.read

        def trickle(fd, size):
            nonlocal now
            now += 1
            return original(fd, min(size, 1))

        with patch.object(bursts.os, "read", side_effect=trickle):
            self.assertIs(reader.read(5), bursts.TIMEOUT)
        self.assertEqual(now, 5)
        self.assertEqual(reader.read(None), first)
        self.assertIs(reader.read(5), bursts.TIMEOUT)
        self.assertEqual(reader.read(6), second)
        self.assertIsNone(reader.read(None))

    def test_strict_wire_validation_and_truncation(self):
        bad_json = b'{"jsonrpc":"2.0","method":"a","method":"b"}'
        for raw in (
            b"Content-Length: 1\r\nContent-Length: 2\r\n\r\n{}",
            b"Content-Length: 99999999\r\n\r\n",
            b"Content-Length: 0\r\n\r\n",
            b"Content-Length: 7\r\n\r\n{",
            b"Content-Length: 1\r",
            b"Content-Length: 2\n\n{}",
            b"Content-Length: " + str(len(bad_json)).encode() + b"\r\n\r\n" + bad_json,
            wire.frame({"jsonrpc": "2.0", "result": None, "id": 2}),
        ):
            with self.subTest(raw=raw):
                reader, writer = self.pipe()
                writer.write(raw)
                writer.close()
                with self.assertRaises(ValueError):
                    reader.read(time.monotonic() + 2)

    def test_bad_header_while_pipe_is_still_open(self):
        reader, writer = self.pipe()
        writer.write(b"Content-Length: -1\r\n\r\n")
        with self.assertRaises(ValueError):
            reader.read(time.monotonic() + 2)
