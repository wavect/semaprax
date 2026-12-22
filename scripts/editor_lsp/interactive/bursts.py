"""Single-reader POSIX deadlines and one pending analysis per open buffer."""

import os
import select
import time

import wire

TIMEOUT = object()


class _Expired(Exception):
    pass


class Reader:
    """Own stdin from the first byte. No buffered reads may precede this one."""

    def __init__(self, reader, *, clock=time.monotonic):
        self._reader = reader
        self._clock = clock
        self._buffer = bytearray()

    def read(self, deadline):
        # Parsing is transactional. A timeout retains the entire unconsumed
        # prefix, even when it cuts through a length field or UTF-8 scalar.
        stream = _Frame(self._reader.fileno(), self._buffer, deadline, self._clock)
        try:
            stream.remaining()
            message = wire.read(stream)
            stream.remaining()
        except _Expired:
            return TIMEOUT
        del self._buffer[: stream.position]
        return message


class _Frame:
    """Supply wire.read with a temporary cursor and only bounded reads."""

    def __init__(self, fd, buffer, deadline, clock):
        self.fd = fd
        self.buffer = buffer
        self.deadline = deadline
        self.clock = clock
        self.position = 0

    def remaining(self):
        if self.deadline is None:
            return None
        delay = self.deadline - self.clock()
        if delay <= 0:
            raise _Expired
        return delay

    def _fill(self):
        # Check the clock even if input never stops being readable. The
        # framing limits plus one chunk bound all data held across timeouts.
        ready, _, _ = select.select([self.fd], [], [], self.remaining())
        if not ready:
            raise _Expired
        self.remaining()
        chunk = os.read(self.fd, 65536)
        if not chunk:
            return False
        self.buffer.extend(chunk)
        return True

    def _take(self, end):
        start = self.position
        self.position = end
        return bytes(memoryview(self.buffer)[start:end])

    def readline(self, limit):
        stop = self.position + limit
        search = self.position
        while True:
            newline = self.buffer.find(b"\n", search, stop)
            if newline != -1:
                return self._take(newline + 1)
            search = len(self.buffer)
            if search >= stop or not self._fill():
                return self._take(min(stop, search))

    def read(self, size):
        # wire.read validates Content-Length before asking for the body.
        end = self.position + size
        while len(self.buffer) < end:
            if not self._fill():
                raise ValueError("truncated frame")
        return self._take(end)


class Scheduler:
    """Deadline order, then URI. A burst can delay its first edit by at most 4 intervals."""

    def __init__(self, delay_ms, *, clock=time.monotonic):
        wire.require(type(delay_ms) is int and delay_ms > 0)
        self._clock = clock
        self._delay = delay_ms / 1000
        self._pending = {}

    def put(self, uri, value):
        wire.require(type(uri) is str and uri)
        wire.require(uri in self._pending or len(self._pending) < 16)
        now = self._clock()
        previous = self._pending.get(uri)
        cap = previous[1] if previous is not None else now + 4 * self._delay
        self._pending[uri] = (min(cap, now + self._delay), cap, value)

    def get(self, uri):
        item = self._pending.get(uri)
        return None if item is None else item[2]

    def cancel(self, uri):
        self._pending.pop(uri, None)

    def clear(self):
        self._pending.clear()

    def deadline(self):
        return min((item[0] for item in self._pending.values()), default=None)

    def drain(self, force=False):
        now = self._clock()
        ready = sorted(
            (due, uri)
            for uri, (due, _, _) in self._pending.items()
            if force or due <= now
        )
        return [(uri, self._pending.pop(uri)[2]) for _, uri in ready]
