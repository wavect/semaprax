"""Fetch one already authorized URL, with no redirects, proxies or credentials.

`validate` and `get` raise ValueError for a URL or destination policy refusal and
OSError for a transport, protocol, size or deadline failure. Messages are fixed
strings, so they never repeat a URL or peer content. The caller authorizes every
hop, including any returned `location`, before calling `get` again.
"""
import ipaddress
import json
import os
import re
import socket
import ssl
import subprocess
import sys
import zlib

LIMIT = 65536  # body bytes, separately before and after decompression
HEADER_LIMIT = 16384
TIMEOUT = 10.0  # wall clock for the whole fetch, including interpreter startup
POLICY_EXIT = 10

_URL = re.compile(
    r"(https?)://([a-z0-9.-]+)(?::([1-9][0-9]{0,4}))?"
    r"(/(?:[A-Za-z0-9._~!$&'()*+,;=:@/?-]|%[0-9A-Fa-f]{2})*)"
)
_LABEL = re.compile(r"[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?")
_STATUS = re.compile(rb"HTTP/1\.[01] ([1-5][0-9]{2})(?: [^\r\n]*)?\r\n")
_HEADER = re.compile(
    rb"([!#$%&'*+.^_`|~0-9A-Za-z-]+):[ \t]*([\t\x20-\x7e\x80-\xff]*)\r\n"
)
_CHUNK = re.compile(rb"([0-9A-Fa-f]{1,8})(?:[ \t]*;[^\r\n]*)?\r\n")
# Same table as src/network_provider/public/address.rs, including its refusal
# of globally reachable exceptions inside special-purpose blocks.
_SPECIAL = tuple(
    ipaddress.ip_network(block)
    for block in (
        "0.0.0.0/8", "10.0.0.0/8", "100.64.0.0/10", "127.0.0.0/8",
        "169.254.0.0/16", "172.16.0.0/12", "192.0.0.0/24", "192.0.2.0/24",
        "192.31.196.0/24", "192.52.193.0/24", "192.88.99.0/24",
        "192.168.0.0/16", "192.175.48.0/24", "198.18.0.0/15",
        "198.51.100.0/24", "203.0.113.0/24", "224.0.0.0/3",
        "2001::/23", "2001:db8::/32", "2002::/16", "2620:4f:8000::/48",
        "3fff::/20",
    )
)
_GLOBAL_V6 = ipaddress.ip_network("2000::/3")


def _split(url):
    """Return (scheme, host, port, target) or raise ValueError."""
    match = None
    if isinstance(url, str) and len(url) <= 2048:
        match = _URL.fullmatch(url)
    if match is None:
        raise ValueError("URL refused")
    scheme, host, port, target = match.groups()
    # A server or proxy may collapse dot segments after policy has matched them.
    path = target.partition("?")[0]
    if any(
        re.sub("%2e", ".", part, flags=re.I) in (".", "..")
        for part in path.split("/")
    ):
        raise ValueError("URL refused")
    if scheme == "http":
        if host != "127.0.0.1" or port is None or int(port) > 65535:
            raise ValueError("URL refused")
        return scheme, host, int(port), target
    labels = host.split(".")
    if (
        port is not None
        or len(host) > 253
        or len(labels) < 2
        or not all(_LABEL.fullmatch(label) for label in labels)
        or not labels[-1][0].isalpha()  # excludes every numeric IPv4 spelling
    ):
        raise ValueError("URL refused")
    return scheme, host, 443, target


def validate(url: str) -> str:
    """Return `url` unchanged, or raise ValueError. This grants no authority."""
    _split(url)
    return url


def _public(address):
    ip = ipaddress.ip_address(address)
    if ip.version == 6 and ip not in _GLOBAL_V6:
        return False
    return not any(ip in block for block in _SPECIAL)


def _resolve(host):
    """Return one (family, address) after every answer passes the public check."""
    answers = socket.getaddrinfo(
        host.encode("ascii"), 443, type=socket.SOCK_STREAM,
        proto=socket.IPPROTO_TCP, flags=socket.AI_ADDRCONFIG,
    )
    if not answers:
        raise OSError("no address")
    if len(answers) > 64:
        raise ValueError("destination refused")
    for family, _, _, _, address in answers:
        if (
            family not in (socket.AF_INET, socket.AF_INET6)
            or address[1] != 443
            or any(address[2:])  # IPv6 flow or scope metadata
            or not _public(address[0])
        ):
            raise ValueError("destination refused")
    return answers[0][0], answers[0][4][0]


class _Lines:
    """Read CRLF lines against one cumulative byte budget."""

    def __init__(self, stream, budget):
        self.stream, self.left = stream, budget

    def next(self):
        line = self.stream.readline(self.left + 1)
        if len(line) > self.left or not line.endswith(b"\r\n"):
            raise OSError("malformed or oversized framing")
        self.left -= len(line)
        return line


def _head(stream):
    lines = _Lines(stream, HEADER_LIMIT)
    while True:
        match = _STATUS.fullmatch(lines.next())
        if match is None:
            raise OSError("malformed status")
        status, headers = int(match[1]), {}
        while (line := lines.next()) != b"\r\n":
            match = _HEADER.fullmatch(line)
            if match is None:
                raise OSError("malformed header")
            name = match[1].decode("ascii").lower()
            headers.setdefault(name, []).append(
                match[2].decode("latin-1").strip(" \t")
            )
        if status == 101:
            raise OSError("protocol switch")
        if status >= 200:
            return status, headers


def _single(headers, name):
    values = headers.get(name, [])
    if len(values) > 1:
        raise OSError("ambiguous header")
    return values[0] if values else ""


def _exact(stream, size):
    data = stream.read(size)
    if len(data) != size:
        raise OSError("incomplete body")
    return data


def _chunked(stream):
    lines, body = _Lines(stream, LIMIT), bytearray()
    while True:
        match = _CHUNK.fullmatch(lines.next())
        if match is None:
            raise OSError("malformed chunk")
        size = int(match[1], 16)
        if size == 0:
            break
        if size > LIMIT - len(body):
            raise OSError("body too large")
        body += _exact(stream, size)
        if _exact(stream, 2) != b"\r\n":
            raise OSError("malformed chunk")
    while lines.next() != b"\r\n":  # discard bounded trailers
        pass
    return bytes(body)


def _body(stream, headers):
    length = _single(headers, "content-length")
    transfer = _single(headers, "transfer-encoding").lower()
    if "transfer-encoding" in headers:
        if transfer != "chunked" or "content-length" in headers:
            raise OSError("ambiguous framing")
        data = _chunked(stream)
    elif "content-length" in headers:
        if re.fullmatch("[0-9]{1,10}", length) is None:
            raise OSError("malformed length")
        if int(length) > LIMIT:
            raise OSError("body too large")
        data = _exact(stream, int(length))
    else:
        data = stream.read(LIMIT + 1)
        if len(data) > LIMIT:
            raise OSError("body too large")

    encoding = _single(headers, "content-encoding").lower()
    if encoding in ("", "identity"):
        return data
    if encoding not in ("gzip", "x-gzip"):
        raise OSError("unsupported encoding")
    decoder = zlib.decompressobj(31)
    try:
        decoded = decoder.decompress(data, LIMIT + 1)
    except zlib.error:
        raise OSError("malformed gzip") from None
    if len(decoded) > LIMIT:
        raise OSError("body too large")
    if not decoder.eof or decoder.unused_data:
        raise OSError("malformed gzip")
    return decoded


def _fetch(url):
    scheme, host, port, target = _split(url)
    if scheme == "https":
        family, address = _resolve(host)
        authority = host
    else:
        family, address = socket.AF_INET, host
        authority = f"{host}:{port}"
    request = (
        f"GET {target} HTTP/1.1\r\nHost: {authority}\r\n"
        "User-Agent: bounded-fetch/1\r\nAccept: text/html, */*;q=0.1\r\n"
        "Accept-Encoding: gzip, identity\r\nConnection: close\r\n\r\n"
    ).encode("ascii")
    with socket.socket(family, socket.SOCK_STREAM) as connection:
        connection.settimeout(TIMEOUT)
        connection.connect((address, port))  # numeric, so no second lookup
        if scheme == "https":
            context = ssl.create_default_context()
            context.set_alpn_protocols(["http/1.1"])
            # An unauthenticated EOF must not pass as the end of a body.
            connection = context.wrap_socket(
                connection, server_hostname=host, suppress_ragged_eofs=False
            )
        with connection:
            connection.sendall(request)
            with connection.makefile("rb") as stream:
                status, headers = _head(stream)
                location = _single(headers, "location")
                if not location.isascii() or "\t" in location:
                    raise OSError("malformed location")
                media = _single(headers, "content-type")
                # Redirect bodies are never used, so they are not read.
                redirect = status in (301, 302, 303, 307, 308) and location
                empty = redirect or status in (204, 304)
                data = b"" if empty else _body(stream, headers)
    return {
        "status": status,
        "media": media.partition(";")[0].strip().lower(),
        "location": location,
    }, data


def get(url: str) -> dict:
    """GET one authorized URL and return status, media, location and data."""
    validate(url)
    # Only a separate process can be stopped during DNS or a trickled response.
    # The reduced environment drops proxy, CA, TLS key log and resolver settings.
    environment = {
        name: os.environ[name]
        for name in ("SYSTEMROOT", "LD_LIBRARY_PATH")
        if name in os.environ
    }
    try:
        child = subprocess.run(
            [sys.executable, "-I", "-B", os.path.abspath(__file__)],
            input=url.encode("ascii"), stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL, env=environment, timeout=TIMEOUT,
        )
    except subprocess.TimeoutExpired:
        raise TimeoutError("fetch deadline exceeded") from None
    except OSError:
        raise OSError("fetch worker unavailable") from None
    if child.returncode == POLICY_EXIT:
        raise ValueError("destination refused")
    if child.returncode != 0:
        raise OSError("fetch failed")
    head, _, data = child.stdout.partition(b"\n")
    try:
        result = json.loads(head)
    except ValueError:
        raise OSError("fetch failed") from None
    result["data"] = data
    return result


def _main():
    try:
        head, data = _fetch(sys.stdin.buffer.read(2049).decode("ascii"))
    except OSError:  # first: a certificate failure is both OSError and ValueError
        return 1
    except ValueError:
        return POLICY_EXIT
    sys.stdout.buffer.write(json.dumps(head).encode("ascii") + b"\n" + data)
    sys.stdout.buffer.flush()
    return 0


if __name__ == "__main__":
    sys.exit(_main())
