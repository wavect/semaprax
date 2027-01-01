"""Stream one explicitly granted HTTPS body to a consumer in bounded blocks.

One connection to a numeric address: no lookup, redirect, retry, proxy or
credential. The request is HTTP/1.0, so a conforming server cannot answer with
chunked framing; any Transfer-Encoding is refused. The body ends at
Content-Length, or at an authenticated TLS close when no length is declared.

Every refusal is a `Failure` whose text is one fixed code. Exceptions from the
`consume` and `cancelled` callbacks propagate unchanged.
"""
import errno
import ipaddress
import math
import re
import select
import socket
import ssl
import time
from collections.abc import Callable
from dataclasses import dataclass, field

BLOCK = 16384  # largest block passed to `consume`
HEADER_LIMIT = 16384  # status line, headers and the blank line together
POLL_SECONDS = 0.05  # longest wait between cancellation checks

CODES = frozenset((
    "policy", "status", "framing", "capacity", "transport", "timeout",
    "cancelled", "exists", "write", "digest", "verifier",
))

_LABEL = re.compile(r"[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?")
_TARGET = re.compile(r"/(?:[A-Za-z0-9._~!$&'()*+,;=:@/?-]|%[0-9A-Fa-f]{2})*")
_STATUS = re.compile(rb"HTTP/1\.[01] ([1-5][0-9]{2})(?: [\t\x20-\x7e\x80-\xff]*)?")
_HEADER = re.compile(
    rb"([!#$%&'*+.^_`|~0-9A-Za-z-]+):([\t\x20-\x7e\x80-\xff]*)"
)
_LENGTH = re.compile(rb"[0-9]{1,19}")


class Failure(Exception):
    """A refusal identified only by one of `CODES`."""

    def __init__(self, code: str):
        if code not in CODES:
            raise ValueError("unknown failure code")
        super().__init__(code)


@dataclass(frozen=True)
class Grant:
    """Authority for one GET. The trusted host supplies every field."""

    # Excluded from repr so a traceback or log cannot disclose them.
    host: str = field(repr=False)  # exact TLS name
    port: int = field(repr=False)
    target: str = field(repr=False)  # origin-form path and query
    address: str = field(repr=False)  # numeric IP to dial
    context: ssl.SSLContext = field(repr=False)


def _integer(value, low, high=None):
    return type(value) is int and value >= low and (high is None or value <= high)


def _validate(grant, limit, deadline):
    """Return the address family, or refuse before any socket exists."""
    valid = (
        isinstance(grant, Grant)
        and isinstance(grant.host, str)
        and len(grant.host) <= 253
        and all(_LABEL.fullmatch(label) for label in grant.host.split("."))
        and _integer(grant.port, 1, 65535)
        and isinstance(grant.target, str)
        and len(grant.target) <= 2048
        and _TARGET.fullmatch(grant.target) is not None
        and isinstance(grant.address, str)
        and "%" not in grant.address  # IPv6 scope
        and isinstance(grant.context, ssl.SSLContext)
        and grant.context.check_hostname
        and grant.context.verify_mode == ssl.CERT_REQUIRED
        # This option would report a truncated stream as a clean close.
        and not grant.context.options & getattr(ssl, "OP_IGNORE_UNEXPECTED_EOF", 0)
        and _integer(limit, 1)
        and type(deadline) in (int, float)
        and math.isfinite(deadline)
    )
    family = None
    if valid:
        try:
            version = ipaddress.ip_address(grant.address).version
            family = socket.AF_INET if version == 4 else socket.AF_INET6
        except ValueError:
            pass
    if family is None:
        raise Failure("policy")
    return family


class _Waiter:
    """Run nonblocking socket calls under one deadline and cancellation poll."""

    def __init__(self, deadline, cancelled):
        self.deadline, self.cancelled = deadline, cancelled

    def check(self):
        if self.cancelled():
            raise Failure("cancelled")
        if time.monotonic() >= self.deadline:
            raise Failure("timeout")

    def wait(self, connection, events):
        poller = select.poll()
        poller.register(connection, events)
        while True:
            self.check()
            left = min(self.deadline - time.monotonic(), POLL_SECONDS)
            if poller.poll(max(1, math.ceil(left * 1000))):
                return

    def call(self, connection, operation, *arguments):
        while True:
            self.check()
            events = None
            try:
                return operation(*arguments)
            except ssl.SSLWantReadError:
                events = select.POLLIN
            except ssl.SSLWantWriteError:
                events = select.POLLOUT
            except OSError:  # includes TLS, certificate and truncation errors
                pass
            # Raised outside the handler so no peer detail stays in __context__.
            if events is None:
                raise Failure("transport")
            self.wait(connection, events)


def _connect(waiter, raw, grant):
    """Connect `raw` and return an authenticated TLS socket that owns it."""
    raw.setblocking(False)
    code = waiter.call(raw, raw.connect_ex, (grant.address, grant.port))
    if code == errno.EINPROGRESS:
        waiter.wait(raw, select.POLLOUT)
        code = waiter.call(raw, raw.getsockopt, socket.SOL_SOCKET, socket.SO_ERROR)
    if code != 0:
        raise Failure("transport")

    def wrap():
        return grant.context.wrap_socket(
            raw,
            server_hostname=grant.host,
            do_handshake_on_connect=False,
            suppress_ragged_eofs=False,  # truncation must not look like an end
        )

    return waiter.call(raw, wrap)


def _request(waiter, connection, grant):
    authority = grant.host if grant.port == 443 else f"{grant.host}:{grant.port}"
    request = memoryview((
        f"GET {grant.target} HTTP/1.0\r\nHost: {authority}\r\n"
        "Accept: */*\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n"
    ).encode("ascii"))
    while request:
        request = request[waiter.call(connection, connection.send, request):]


def _head(waiter, connection):
    """Return the bounded header block and any body bytes read with it."""
    data = bytearray()
    while (end := data.find(b"\r\n\r\n")) < 0:
        if len(data) >= HEADER_LIMIT:
            raise Failure("framing")
        part = waiter.call(connection, connection.recv, HEADER_LIMIT - len(data))
        if not part:
            raise Failure("transport")
        data += part
    return bytes(data[:end]), bytes(data[end + 4:])


def _framing(head, limit):
    """Validate the response head. Return the length, or None for TLS close."""
    status, *lines = head.split(b"\r\n")
    match = _STATUS.fullmatch(status)
    if match is None:
        raise Failure("framing")
    if match[1] != b"200":
        raise Failure("status")
    headers = {}
    for line in lines:
        match = _HEADER.fullmatch(line)
        if match is None:
            raise Failure("framing")
        headers.setdefault(match[1].lower(), []).append(match[2].strip(b" \t"))
    encodings = headers.get(b"content-encoding", [b"identity"])
    if (
        b"transfer-encoding" in headers
        or len(encodings) != 1
        or encodings[0].lower() != b"identity"
    ):
        raise Failure("framing")
    lengths = headers.get(b"content-length")
    if lengths is None:
        return None
    if len(lengths) != 1 or _LENGTH.fullmatch(lengths[0]) is None:
        raise Failure("framing")
    length = int(lengths[0])
    if length > limit:
        raise Failure("capacity")
    return length


def _body(waiter, connection, block, length, limit, consume):
    """Deliver the body. `block` holds bytes that arrived with the head."""
    if length is not None:
        # Bytes after the declared length are not part of this response.
        block = block[:length]
    total = 0
    while True:
        if block:
            total += len(block)
            if total > limit:
                raise Failure("capacity")  # the crossing block is not delivered
            consume(block)
        if total == length:
            break
        # Without a length, one byte of room past the limit detects an excess.
        room = (limit + 1 if length is None else length) - total
        block = waiter.call(connection, connection.recv, min(BLOCK, room))
        if not block:
            if length is not None:
                raise Failure("transport")
            break
    waiter.check()


def download(
    grant: Grant,
    limit: int,
    deadline: float,
    cancelled: Callable[[], bool],
    consume: Callable[[bytes], None],
) -> None:
    """GET the granted target and pass its body to `consume` in order.

    `deadline` is absolute `time.monotonic()` seconds. Blocks are nonempty, at
    most `BLOCK` bytes, and never total more than `limit`. Delivery starts only
    after the head is valid, but a later failure can follow delivered blocks, so
    the caller must discard them unless this returns. The next read waits for
    `consume`, which must bound its own blocking: it is not interrupted.
    """
    family = _validate(grant, limit, deadline)
    waiter = _Waiter(deadline, cancelled)
    waiter.check()
    try:
        raw = socket.socket(family, socket.SOCK_STREAM)
    except OSError:
        raw = None
    if raw is None:
        raise Failure("transport")
    with raw, _connect(waiter, raw, grant) as connection:
        waiter.call(connection, connection.do_handshake)
        if (
            connection.version() not in ("TLSv1.2", "TLSv1.3")
            or connection.selected_alpn_protocol() not in (None, "http/1.1")
        ):
            raise Failure("transport")
        _request(waiter, connection, grant)
        head, block = _head(waiter, connection)
        length = _framing(head, limit)
        _body(waiter, connection, block, length, limit, consume)
