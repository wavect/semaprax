"""Small POSIX client for the local workspace benchmarks. Python 3.11+."""

from collections import deque
from dataclasses import dataclass
import json
import os
import re
import select
import time

from .common import parse, require

MAX_REPLY = 4 << 20  # Experiment limit, below the service protocol ceiling.
IDENTITIES = ("workspace_revision", "project_revision", "image_digest")
PROTOCOL = "semaprax.semantic-workspace-service-transport"
DIGEST = re.compile(r"sha256:[0-9a-f]{64}")


def remaining(deadline):
    left = deadline - time.monotonic_ns()
    if left <= 0:
        raise TimeoutError("service exchange deadline")
    return left / 1e9


class Frames:
    def __init__(self, fd):
        self.fd = fd
        os.set_blocking(fd, False)
        self.buffer = bytearray()

    def read(self, deadline):
        begin = 0
        while True:
            left = remaining(deadline)
            pos = self.buffer.find(b"\n", begin)
            if pos >= 0:
                frame = bytes(self.buffer[: pos + 1])
                del self.buffer[: pos + 1]
                return frame
            begin = len(self.buffer)
            require(begin < MAX_REPLY, "service_frame_too_large")
            if not select.select([self.fd], [], [], left)[0]:
                raise TimeoutError("service reply deadline")
            try:
                block = os.read(self.fd, min(MAX_REPLY - begin, 65536))
            except BlockingIOError:
                continue
            require(bool(block), "unterminated_service_reply")
            self.buffer.extend(block)


@dataclass(frozen=True)
class Ticket:
    serial: int
    base: str | None
    start: int
    encoded: int
    deadline: int


def decode(raw, ticket, *, expected_error="SPX-P201"):
    reply = parse(raw)
    require(
        isinstance(reply, dict)
        and reply.get("jsonrpc") == "2.0"
        and type(reply.get("id")) is int
        and reply["id"] == ticket.serial,
        "unmatched_service_reply",
    )
    failed = "error" in reply
    key = "error" if failed else "result"
    require(
        set(reply) == {"jsonrpc", "id", key} and isinstance(reply[key], dict), "ambiguous_service_reply"
    )
    result = reply[key]
    data = result.get("data") if failed else result
    schema = "error" if failed else "result"
    require(
        isinstance(data, dict)
        and data.get("authority") is False
        and data.get("schema") == f"{PROTOCOL}-{schema}.v1"
        and data.get("protocol") == PROTOCOL + ".v1",
        "invalid_service_envelope",
    )
    if failed:
        diagnostics = data.get("diagnostics")
        require(
            ticket.base is not None
            and type(result.get("code")) is int
            and result["code"] == -32000
            and set(result) == {"code", "message", "data"}
            and isinstance(result["message"], str)
            and isinstance(diagnostics, list)
            and 1 <= len(diagnostics) <= 64
            and any(
                isinstance(d, dict) and d.get("severity") == "error" and d.get("code") == expected_error
                for d in diagnostics
            ),
            "unexpected_service_failure",
        )
        return reply
    payload = data.get("payload")
    require(
        isinstance(payload, dict) and isinstance(payload.get("value"), dict), "missing_service_receipt"
    )
    require(
        isinstance(payload.get("receipt_digest"), str) and DIGEST.fullmatch(payload["receipt_digest"]),
        "invalid_receipt_digest",
    )
    value = payload["value"]
    kind = "work" if ticket.base is None else "refresh"
    require(
        value.get("schema") == f"semaprax.semantic-workspace-service-{kind}.v1"
        and value.get("authority") is False,
        "wrong_service_receipt",
    )
    for field in IDENTITIES:
        identity = data.get(field)
        require(
            isinstance(identity, str) and DIGEST.fullmatch(identity) and identity == value.get(field),
            "inconsistent_service_identity",
            field,
        )
    if ticket.base is not None:
        require(
            type(payload.get("generation_reused")) is bool
            and payload["generation_reused"] is value.get("generation_arc_reused"),
            "inconsistent_service_reuse",
        )
        require(
            payload.get("old_workspace_revision") == ticket.base == value.get("old_workspace_revision"),
            "stale_service_base",
        )
    return reply


class Client:
    def __init__(self, proc):
        self.input = proc.stdin.fileno()
        os.set_blocking(self.input, False)
        self.frames = Frames(proc.stdout.fileno())
        self.serial = 0
        self.pending = deque()

    def send(self, method, params, timeout=30):
        start = time.monotonic_ns()
        deadline = start + int(timeout * 1e9)
        self.serial += 1
        body = (
            json.dumps(dict(jsonrpc="2.0", method=method, id=self.serial, params=params)).encode()
            + b"\n"
        )
        ticket = Ticket(
            self.serial, params.get("expected_workspace_revision"), start, time.monotonic_ns(), deadline
        )
        view = memoryview(body)
        while view:
            if not select.select([], [self.input], [], remaining(deadline))[1]:
                raise TimeoutError("service write deadline")
            try:
                view = view[os.write(self.input, view) :]
            except BlockingIOError:
                continue
        self.last_request = body  # complete bytes actually written through LF
        self.pending.append(ticket)
        return ticket

    def receive(self, ticket, *, expected_error="SPX-P201"):
        require(self.pending and self.pending[0] is ticket, "unexpected_service_ticket")
        raw = self.frames.read(ticket.deadline)
        reply = decode(raw, ticket, expected_error=expected_error)
        end = time.monotonic_ns()
        remaining(ticket.deadline)
        self.pending.popleft()
        self.last_frame = raw  # exact LF-terminated bytes for paired comparisons
        return reply, dict(
            serialize=(ticket.encoded - ticket.start) // 1000,
            roundtrip=(end - ticket.encoded) // 1000,
            total=(end - ticket.start) // 1000,
        )

    def finish(self):
        require(
            not self.pending and not self.frames.buffer and os.read(self.frames.fd, 1) == b"",
            "unexpected_service_tail",
        )
