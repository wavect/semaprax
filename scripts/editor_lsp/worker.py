"""Bounded persistent adapter for standalone compiler diagnostics."""

import os
import selectors
import subprocess
import time

import launch

SOURCE_LIMIT = 256 << 10
FRAME_LIMIT = 1 << 20
REPLY_LIMIT = 4 << 20
SESSION_INPUT = 8 << 20
SESSION_OUTPUT = 16 << 20
TIMEOUT = 30


def _unique(pairs):
    out = {}
    for key, value in pairs:
        if key in out:
            raise ValueError("duplicate JSON key")
        out[key] = value
    return out


def _diagnostics(frame, request, source):
    import hashlib
    import json

    def fail():
        raise ValueError("invalid compiler verdict")

    try:
        doc = json.loads(frame, object_pairs_hook=_unique)
        digest = "sha256:" + hashlib.sha256(request).hexdigest()
        if (
            type(doc) is not dict
            or set(doc) != {"schema", "request", "items"}
            or doc["schema"] != "semaprax.check-verdict.v1"
            or doc["request"] != digest
        ):
            fail()
        items = doc["items"]
        if (
            type(items) is not list
            or len(items) != 1
            or type(items[0]) is not list
            or not items[0]
        ):
            fail()
        item = items[0]
        if type(item[0]) is not int or item[0] not in (0, 1):
            fail()
        rows = item[1:]

        def boundary(i):
            return i == len(source) or source[i] & 0xC0 != 0x80

        for row in rows:
            if type(row) is not dict or set(row) != {
                "code",
                "severity",
                "message",
                "path",
                "location",
                "help",
            }:
                fail()
            if (
                type(row["code"]) is not str
                or not row["code"]
                or row["severity"] not in ("error", "warning")
                or type(row["message"]) is not str
                or row["path"] not in (None, "probe.spx")
                or (row["help"] is not None and type(row["help"]) is not str)
            ):
                fail()
            loc = row["location"]
            if loc is not None:
                if (
                    type(loc) is not dict
                    or set(loc) != {"line", "column", "start", "end"}
                    or any(type(loc[k]) is not int for k in loc)
                    or loc["line"] < 1
                    or loc["column"] < 1
                    or not (0 <= loc["start"] <= loc["end"] <= len(source))
                    or not boundary(loc["start"])
                    or not boundary(loc["end"])
                ):
                    fail()
        if bool(item[0]) != any(row["severity"] == "error" for row in rows):
            fail()
        return item[0], rows
    except (UnicodeError, json.JSONDecodeError, KeyError, TypeError) as exc:
        raise ValueError("invalid compiler verdict") from exc


class Worker:
    def __init__(self, compiler, scratch):
        self._compiler = os.fspath(compiler)
        self._scratch = os.fspath(scratch)
        launch.validate(self._compiler, self._scratch)
        self.proc = None
        self.closed = False
        self.direct_only = False
        self.items = self.frames = self.sent = self.received = self.status = 0

    # Import the host path API only for one-shot projection clients.
    @property
    def compiler(self):
        from pathlib import Path

        return Path(self._compiler)

    @property
    def scratch(self):
        from pathlib import Path

        return Path(self._scratch)

    def start(self, prepared=None):
        if self.closed or self.proc is not None:
            raise ValueError("worker already used")

        self.proc = (
            launch.spawn(self._compiler, self._scratch)
            if prepared is None
            else prepared
        )
        self.items = self.frames = self.sent = self.received = self.status = 0

    def _exchange(self, wire, *, limit=REPLY_LIMIT):
        deadline = time.monotonic() + TIMEOUT
        sent = 0
        reply = bytearray()
        with selectors.DefaultSelector() as sel:
            sel.register(self.proc.stdin, selectors.EVENT_WRITE, "in")
            sel.register(self.proc.stdout, selectors.EVENT_READ, "out")
            sel.register(self.proc.stderr, selectors.EVENT_READ, "err")
            while True:
                wait = deadline - time.monotonic()
                if wait <= 0:
                    raise ValueError("compiler timeout")
                events = sel.select(wait)
                if not events:
                    raise ValueError("compiler timeout")
                for key, _ in events:
                    if key.data == "in":
                        n = os.write(key.fd, wire[sent:])
                        if n <= 0:
                            raise ValueError("compiler input closed")
                        sent += n
                        if sent == len(wire):
                            sel.unregister(key.fileobj)
                    else:
                        data = os.read(key.fd, 65536)
                        if not data:
                            raise ValueError("compiler pipe closed")
                        if key.data == "err":
                            raise ValueError("compiler stderr")
                        reply.extend(data)
                        if len(reply) > limit:
                            raise ValueError("compiler reply limit")
                        if b"\n" in data:
                            if (
                                sent != len(wire)
                                or reply[-1:] != b"\n"
                                or reply.count(b"\n") != 1
                                or b"\r" in reply
                            ):
                                raise ValueError("invalid compiler framing")
                            return bytes(reply)

    def check(self, source: bytes) -> list[dict]:
        return self._request(source, inventory=None)

    def outline(self, source: bytes) -> list[dict] | None:
        return self._request(source, inventory="outline")

    def symbols(self, source, declarations):
        return self._request(source, inventory="symbols", declarations=declarations)

    def modules(self, sources):
        return self._request(sources, inventory="modules")

    def review(self, sources):
        if self.direct_only:
            # The direct inventory refuses every function value and invoke.
            # Both extra lanes are therefore empty by construction. Select
            # this profile before reading input, never on a failed review.
            from modules import Projection

            direct = self.modules(sources)
            if direct is None:
                return None, []
            return Projection(dict(direct, references=[], indirect=[]), sources), []
        return self._request(sources, inventory="moduleReview")

    def _request(self, source, *, inventory, declarations=None):
        import json

        if self.closed:
            raise ValueError("worker closed")
        try:
            grouped = inventory in ("modules", "moduleReview")
            sources = source if grouped else [source]
            if (
                type(sources) is not list
                or not (2 if grouped else 1) <= len(sources) <= 16
                or any(type(s) is not bytes for s in sources)
                or sum(map(len, sources)) > SOURCE_LIMIT
            ):
                raise ValueError("invalid source")
            texts = [s.decode("utf-8") for s in sources]
            payload = texts
            if grouped:
                payload = {inventory: texts}
            elif inventory == "outline":
                payload = texts[0]
            elif inventory == "symbols":
                payload = {"symbols": texts[0]}
            request = json.dumps(
                payload, ensure_ascii=False, separators=(",", ":")
            ).encode("utf-8")
            if len(request) > FRAME_LIMIT:
                if grouped:
                    return (None, []) if inventory == "moduleReview" else None
                raise ValueError("request limit")
            wire = request + b"\n"
            if self.proc is not None and (
                self.frames == 64
                or self.items + len(sources) > 128
                or self.sent + len(wire) > SESSION_INPUT
                or self.received > SESSION_OUTPUT - REPLY_LIMIT
            ):
                self._finish()
            if self.proc is None:
                self.start()
            reply = self._exchange(wire)
            if inventory:
                from wire import decode

                receipt = decode(reply[:-1])
                if inventory == "moduleReview":
                    from modules import validate_review

                    rows = validate_review(sources, request, receipt)
                elif inventory == "modules":
                    from modules import validate

                    rows = validate(sources, request, receipt)
                elif inventory == "symbols":
                    from navigation import validate_symbols

                    rows = validate_symbols(source, declarations, receipt)
                else:
                    from outline import validate

                    rows = validate(source, receipt, allow_refusal=True)
                status = 0
            else:
                status, rows = _diagnostics(reply[:-1], request, source)
            self.frames += 1
            self.items += len(sources)
            self.sent += len(wire)
            self.received += len(reply)
            self.status = max(self.status, status)
            return rows
        except (OSError, UnicodeError, ValueError, subprocess.SubprocessError) as exc:
            self.abort()
            raise ValueError("compiler worker failed") from exc

    def _finish(self):
        proc = self.proc
        if proc is None:
            return
        proc.stdin.close()
        deadline = time.monotonic() + TIMEOUT
        with selectors.DefaultSelector() as sel:
            sel.register(proc.stdout, selectors.EVENT_READ)
            sel.register(proc.stderr, selectors.EVENT_READ)
            while sel.get_map():
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    raise ValueError("compiler shutdown timeout")
                events = sel.select(remaining)
                if not events:
                    raise ValueError("compiler shutdown timeout")
                for key, _ in events:
                    if os.read(key.fd, 65536):
                        raise ValueError("unexpected compiler output")
                    sel.unregister(key.fileobj)
        if proc.wait(timeout=max(0.01, deadline - time.monotonic())) != self.status:
            raise ValueError("compiler aggregate exit mismatch")
        proc.stdout.close()
        proc.stderr.close()
        self.proc = None

    def close(self):
        # The compiler disallows empty sessions. A prewarmed worker with
        # no requests has no verdicts or aggregate exit status to validate.
        if self.proc is not None and not self.frames:
            self.abort()
            return
        if self.closed:
            return
        try:
            self._finish()
        except (OSError, ValueError, subprocess.SubprocessError) as exc:
            self.abort()
            raise ValueError("compiler worker shutdown failed") from exc
        self.closed = True

    def abort(self):
        self.closed = True
        if self.proc is not None:
            proc, self.proc = self.proc, None
            launch.reap(proc)
