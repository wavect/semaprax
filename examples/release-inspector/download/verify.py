"""Check bounded release downloads against a disposable loopback TLS fixture.

usage: python3 -I -B verify.py ABSOLUTE_BINARY EMPTY_SCRATCH_DIRECTORY

OPENSSL may name the openssl executable. Nothing outside 127.0.0.1 is contacted.
"""

import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import socket
import ssl
import stat
import subprocess
import sys
import tempfile
import threading
import time
import traceback
import tracemalloc
from unittest import mock

# Isolated mode leaves the script directory off the path.
sys.path.insert(0, str(Path(__file__).resolve().parent))

import fetch  # noqa: E402
import transport  # noqa: E402

BLOCK = 16384
SECRET = "sentinel-7f3a91"
NAME = "release.bin"
SMALL = bytes(range(256)) * 256
LARGE = hashlib.shake_256(b"synthetic release").digest(6 * 1024 * 1024 + 17)

OPENSSL_CONFIG = """\
[req]
distinguished_name = dn
prompt = no
[dn]
CN = disposable download fixture
[ca]
basicConstraints = critical,CA:TRUE
keyUsage = critical,keyCertSign,cRLSign
subjectKeyIdentifier = hash
[leaf]
basicConstraints = critical,CA:FALSE
keyUsage = critical,digitalSignature,keyEncipherment
extendedKeyUsage = serverAuth
subjectAltName = DNS:localhost
subjectKeyIdentifier = hash
authorityKeyIdentifier = keyid
"""


def check(condition, message):
    if not condition:
        raise AssertionError(message)


def certificates(directory):
    openssl = os.environ.get("OPENSSL") or shutil.which("openssl")
    check(openssl, "openssl is required for the fixture certificate")
    directory.mkdir(mode=0o700)
    (directory / "fixture.cnf").write_text(OPENSSL_CONFIG)
    for command in (
        "req -x509 -newkey rsa:2048 -nodes -sha256 -days 2 -config fixture.cnf"
        " -extensions ca -keyout ca.key -out ca.pem",
        "req -newkey rsa:2048 -nodes -sha256 -config fixture.cnf -subj /CN=localhost"
        " -keyout leaf.key -out leaf.csr",
        "x509 -req -sha256 -days 2 -in leaf.csr -CA ca.pem -CAkey ca.key -set_serial 2"
        " -extfile fixture.cnf -extensions leaf -out leaf.pem",
    ):
        result = subprocess.run(
            [openssl, *command.split()],
            cwd=directory,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=60,
        )
        check(result.returncode == 0, f"openssl failed: {result.stderr!r}")


class Server:
    """Route each request path to one scripted raw response."""

    def __init__(self, tls):
        self.context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        self.context.load_cert_chain(tls / "leaf.pem", tls / "leaf.key")
        self.routes = {}
        self.requests = []
        self.sent = 0
        self.listener = socket.create_server(("127.0.0.1", 0))
        # A fixed send buffer keeps the backpressure check meaningful.
        self.listener.setsockopt(socket.SOL_SOCKET, socket.SO_SNDBUF, 65536)
        self.port = self.listener.getsockname()[1]
        threading.Thread(target=self.accept, daemon=True).start()

    def accept(self):
        while True:
            try:
                raw, _ = self.listener.accept()
            except OSError:
                return
            threading.Thread(target=self.serve, args=(raw,), daemon=True).start()

    def serve(self, raw):
        raw.settimeout(30)
        try:
            with raw, self.context.wrap_socket(raw, server_side=True) as conn:
                request = b""
                while not request.endswith(b"\r\n\r\n"):
                    piece = conn.recv(4096)
                    if not piece:
                        return
                    request += piece
                self.requests.append(request)
                path = request.split(b" ", 2)[1].split(b"?")[0].decode()
                if self.routes[path](conn) != "abrupt":
                    conn.unwrap()
        except OSError:
            pass  # Refusing clients disconnect early.

    def send(self, conn, data, steps=(BLOCK,)):
        view, at, turn = memoryview(data), 0, 0
        while at < len(view):
            piece = view[at : at + steps[turn % len(steps)]]
            conn.sendall(piece)
            at, turn = at + len(piece), turn + 1
            self.sent += len(piece)


def head(length=None, status="200 OK", extra=()):
    lines = [f"HTTP/1.1 {status}", "Connection: close", *extra]
    if length is not None:
        lines.append(f"Content-Length: {length}")
    return ("\r\n".join(lines) + "\r\n\r\n").encode()


def hold(conn):
    """Stay silent until the client disconnects."""
    conn.recv(1)
    return "abrupt"


class Suite:
    def __init__(self, binary, scratch):
        self.binary, self.scratch = binary, scratch
        self.passed = 0
        certificates(scratch / "tls")
        self.trust = ssl.create_default_context(cafile=scratch / "tls" / "ca.pem")
        self.server = Server(scratch / "tls")

    def grant(self, label, **changes):
        fields = {
            "host": "localhost",
            "port": self.server.port,
            "target": f"/{label}?token={SECRET}",
            "address": "127.0.0.1",
            "context": self.trust,
        }
        return transport.Grant(**(fields | changes))

    def directory(self, label):
        path = self.scratch / f"case-{label}"
        path.mkdir()
        return path

    def route(self, label, serve):
        self.server.routes[f"/{label}"] = serve

    def body(self, label, data, *, length=True, steps=(BLOCK,)):
        def serve(conn):
            conn.sendall(head(len(data) if length else None))
            self.server.send(conn, data, steps)

        self.route(label, serve)

    def succeeds(self, label, data, **options):
        directory = self.directory(label)
        if "replay" not in options:
            options["grant"] = self.grant(label)
        result = fetch.acquire(
            self.binary,
            options.pop("grant", None),
            directory,
            NAME,
            options.pop("limit", len(data)),
            expected=hashlib.sha256(data).hexdigest(),
            timeout=60.0,
            **options,
        )
        check(set(result) == {"bytes", "peak_block", "sha256"}, f"{label}: keys")
        check(result["bytes"] == len(data), f"{label}: byte count")
        check(result["sha256"] == hashlib.sha256(data).hexdigest(), f"{label}: sha256")
        check(0 < result["peak_block"] <= BLOCK, f"{label}: peak block")
        check(os.listdir(directory) == [NAME], f"{label}: staging remains")
        check((directory / NAME).read_bytes() == data, f"{label}: exact bytes")
        self.passed += 1
        return result

    def refuses(self, label, code, *, directory=None, keep=None, within=10.0, **options):
        """Require one failure code, and only the `keep` files afterwards."""
        directory = directory or self.directory(label)
        arguments = {
            "verifier": self.binary,
            "grant": None if "replay" in options else self.grant(label),
            "directory": directory,
            "name": NAME,
            "limit": len(SMALL),
        } | options
        started = time.monotonic()
        try:
            fetch.acquire(**arguments)
        except transport.Failure as failure:
            check(str(failure) == code, f"{label}: {failure} instead of {code}")
            shown = "".join(traceback.format_exception(failure))
            for private in (SECRET, str(directory)):
                check(private not in shown, f"{label}: failure leaks an input")
        else:
            raise AssertionError(f"{label}: accepted instead of {code}")
        check(time.monotonic() - started < within, f"{label}: late refusal")
        found = {path.name: path.read_bytes() for path in directory.iterdir()}
        check(found == (keep or {}), f"{label}: files {sorted(found)}")
        self.passed += 1


def transfers(suite):
    """Compare two sizes under one block budget, then replay both offline."""
    report = {}
    tracemalloc.start()
    for label, data in (("small", SMALL), ("large", LARGE)):
        suite.body(label, data)
        tracemalloc.reset_peak()
        before = tracemalloc.get_traced_memory()[0]
        directory = suite.directory(f"{label}-measured")
        result = fetch.acquire(
            suite.binary, suite.grant(label), directory, NAME, len(LARGE), timeout=60.0
        )
        peak = tracemalloc.get_traced_memory()[1] - before
        check(result["bytes"] == len(data), f"{label}: measured byte count")
        check(0 < result["peak_block"] <= BLOCK, f"{label}: measured peak block")
        report[label] = {
            "bytes": result["bytes"],
            "peak_block": result["peak_block"],
            "python_peak": peak,
        }
    tracemalloc.stop()
    growth = report["large"]["python_peak"] - report["small"]["python_peak"]
    check(growth < 1024 * 1024, f"peak memory follows input length: {report}")

    for label, data in (("small", SMALL), ("large", LARGE)):
        live = suite.succeeds(label, data)
        count = len(suite.server.requests)
        with (mock.patch.object(socket.socket, "connect", side_effect=AssertionError),
              mock.patch.object(socket.socket, "connect_ex", side_effect=AssertionError)):
            replay = suite.succeeds(f"{label}-replay", data, replay=io.BytesIO(data))
        check(len(suite.server.requests) == count, "replay used the network")
        for key in ("bytes", "sha256"):
            check(live[key] == replay[key], f"{label}: replay {key}")

    suite.body("segments", SMALL, steps=(1, 7, 4095, 333))
    suite.succeeds("segments", SMALL)
    suite.body("unknown", SMALL, length=False)
    suite.succeeds("unknown", SMALL)
    return report


def consumer(suite):
    """The transport waits for its consumer and validates before calling it."""
    suite.body("backpressure", LARGE)
    digest, sizes, sent = hashlib.sha256(), [], []

    def consume(block):
        if not sizes:
            time.sleep(0.5)
            sent.append(suite.server.sent - start)
        sizes.append(len(block))
        digest.update(block)

    start = suite.server.sent
    transport.download(
        suite.grant("backpressure"),
        len(LARGE),
        time.monotonic() + 60,
        lambda: False,
        consume,
    )
    check(sent[0] < len(LARGE) // 2, f"no backpressure: {sent[0]} bytes sent")
    check(0 < min(sizes) and max(sizes) <= BLOCK, "consumer block size")
    check(digest.digest() == hashlib.sha256(LARGE).digest(), "consumer bytes")
    suite.passed += 1

    for label, code, reply in (
        ("early-status", "status", head(4, "302 Found", ["Location: /moved"])),
        ("early-framing", "framing", head("4x")),
    ):
        suite.route(label, lambda conn, reply=reply: conn.sendall(reply + b"body"))
        blocks = []
        try:
            transport.download(
                suite.grant(label),
                100,
                time.monotonic() + 10,
                lambda: False,
                blocks.append,
            )
        except transport.Failure as failure:
            check(str(failure) == code, f"{label}: {failure} instead of {code}")
        else:
            raise AssertionError(f"{label}: accepted")
        check(not blocks, f"{label}: consumer ran before validation")
        suite.passed += 1


def authority(suite):
    requests = len(suite.server.requests)
    suite.body("denied", SMALL)
    suite.refuses("no-grant", "policy", grant=None)
    suite.refuses("split", "policy", grant=suite.grant("x", target="/denied\r\nX: y"))
    for index, name in enumerate(("", ".", "..", "../escaped", "nested/file", "/escaped")):
        suite.refuses(f"name-{index}", "policy", grant=suite.grant("denied"), name=name)
    check(not (suite.scratch / "escaped").exists(), "destination escaped")
    try:
        fetch.acquire(suite.binary, suite.grant("denied"), None, NAME, len(SMALL))
    except transport.Failure as failure:
        check(str(failure) == "policy", f"no directory: {failure}")
    else:
        raise AssertionError("no directory: accepted")
    suite.passed += 1

    suite.refuses(
        "wrong-name", "transport", grant=suite.grant("denied", host="other.invalid")
    )
    untrusted = ssl.create_default_context(cafile=None)
    suite.refuses(
        "untrusted", "transport", grant=suite.grant("denied", context=untrusted)
    )
    check(len(suite.server.requests) == requests, "a denied case sent a request")


def destinations(suite):
    suite.body("existing", SMALL)
    directory = suite.directory("existing")
    (directory / NAME).write_bytes(b"original")
    suite.refuses("existing", "exists", directory=directory, keep={NAME: b"original"})

    suite.body("dangling", SMALL)
    directory = suite.directory("dangling")
    (directory / NAME).symlink_to("absent")
    try:
        fetch.acquire(
            suite.binary, suite.grant("dangling"), directory, NAME, len(SMALL)
        )
    except transport.Failure as failure:
        check(str(failure) == "exists", f"dangling: {failure}")
    else:
        raise AssertionError("dangling: accepted")
    check(os.listdir(directory) == [NAME], "dangling: files")
    check(os.readlink(directory / NAME) == "absent", "dangling: link replaced")
    suite.passed += 1

    directory = suite.directory("competing")

    def compete(conn):
        conn.sendall(head(len(SMALL)))
        suite.server.send(conn, SMALL[:40000])
        (directory / NAME).write_bytes(b"competitor")
        suite.server.send(conn, SMALL[40000:])

    suite.route("competing", compete)
    suite.refuses(
        "competing", "exists", directory=directory, keep={NAME: b"competitor"}
    )


def responses(suite):
    suite.route(
        "redirect",
        lambda conn: conn.sendall(head(4, "302 Found", ["Location: /small"]) + b"body"),
    )
    requests = len(suite.server.requests)
    suite.refuses("redirect", "status")
    check(len(suite.server.requests) == requests + 1, "redirect was followed")
    suite.route(
        "missing", lambda conn: conn.sendall(head(4, "404 Not Found") + b"body")
    )
    suite.refuses("missing", "status")
    suite.route(
        "conflict",
        lambda conn: conn.sendall(head(4, extra=["Content-Length: 5"]) + b"body"),
    )
    suite.refuses("conflict", "framing")

    def declared(conn):
        conn.sendall(head(len(SMALL) + 1))
        return hold(conn)

    suite.route("declared", declared)
    suite.refuses("declared", "capacity")
    suite.body("actual", SMALL + b"!", length=False)
    suite.refuses("actual", "capacity")
    suite.refuses("replay-size", "capacity", replay=io.BytesIO(SMALL + b"!"))

    wrong = "0" * 64
    suite.body("digest", SMALL)
    suite.refuses("digest", "digest", expected=wrong)
    suite.refuses(
        "replay-digest", "digest", expected=wrong, replay=io.BytesIO(SMALL)
    )

    for label, length in (("cut-declared", len(SMALL)), ("cut-unknown", None)):

        def cut(conn, length=length):
            conn.sendall(head(length))
            suite.server.send(conn, SMALL[:40000])
            return "abrupt"

        suite.route(label, cut)
        # The disconnect comes first, so the wrong digest must not replace it.
        suite.refuses(label, "transport", expected=wrong)


def interruptions(suite):
    started = threading.Event()

    def stall(conn):
        conn.sendall(head(len(SMALL)))
        suite.server.send(conn, SMALL[:40000])
        started.set()
        return hold(conn)

    suite.route("cancel", stall)
    suite.refuses("cancel", "cancelled", cancelled=started.is_set)
    check(started.is_set(), "cancel: transfer never started")
    suite.refuses(
        "replay-cancel", "cancelled", cancelled=lambda: True, replay=io.BytesIO(SMALL)
    )
    suite.route("stall-body", stall)
    suite.refuses("stall-body", "timeout", timeout=1.0)
    suite.route("stall-head", hold)
    suite.refuses("stall-head", "timeout", timeout=1.0)


def faults(suite):
    real, calls = os.write, []

    def regular(descriptor):
        return stat.S_ISREG(os.fstat(descriptor).st_mode)

    def failing(descriptor, data):
        if not regular(descriptor):
            return real(descriptor, data)
        calls.append(len(data))
        if len(calls) == 1:
            return real(descriptor, data)
        raise OSError(28, f"synthetic full disk {SECRET}")

    def short(descriptor, data):
        return real(descriptor, data[:1000] if regular(descriptor) else data)

    suite.body("write", SMALL)
    with mock.patch.object(os, "write", failing):
        suite.refuses("write", "write")
    check(len(calls) >= 2, "write: the fault was never reached")
    suite.body("short-write", SMALL)
    with mock.patch.object(os, "write", short):
        suite.succeeds("short-write", SMALL)

    broken = suite.scratch / "broken-verifier"
    broken.write_text("#!/bin/sh\ncat >/dev/null\nexit 1\n")
    broken.chmod(0o700)
    suite.body("verifier", SMALL)
    suite.refuses("verifier", "verifier", verifier=str(broken))


def main():
    if len(sys.argv) != 3 or not all(os.path.isabs(path) for path in sys.argv[1:]):
        raise SystemExit(__doc__)
    binary, scratch = sys.argv[1], Path(sys.argv[2])
    check(os.access(binary, os.X_OK), "the binary is not executable")
    check(scratch.is_dir() and not os.listdir(scratch), "scratch must be empty")
    temporary = scratch / "tmp"
    temporary.mkdir()
    tempfile.tempdir = str(temporary)

    for args in (("download", "0", "-"), ("download", "1073741825", "-"),
                 ("download", "1024", "abc"), ("other", "1024", "-")):
        denied = subprocess.run([binary, *args], stdin=subprocess.DEVNULL,
                                capture_output=True, timeout=5)
        check(denied.returncode == 2 and not denied.stdout, "invalid request accepted")

    suite = Suite(binary, scratch)
    try:
        report = transfers(suite)
        for group in (
            consumer,
            authority,
            destinations,
            responses,
            interruptions,
            faults,
        ):
            group(suite)
    finally:
        suite.server.listener.close()
    check(not os.listdir(temporary), "temporary files remain")
    for request in suite.server.requests:
        lowered = request.lower()
        check(lowered.startswith(b"get /"), "unexpected method")
        for header in (b"authorization:", b"cookie:", b"referer:"):
            check(header not in lowered, "request carries ambient credentials")
    print(json.dumps({"passed": suite.passed, "transfers": report}, sort_keys=True))


if __name__ == "__main__":
    main()
