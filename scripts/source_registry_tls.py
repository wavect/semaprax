"""Disposable loopback HTTPS acceptance controls for the source registry test."""

import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import ssl
import subprocess
import threading


def check_tls(test, run, root, registry, pin, consumer, subject):
    """Exercise only a scratch-local TLS registry; never forward credentials."""
    openssl = os.environ.get("OPENSSL", "")
    if not openssl or not Path(openssl).is_absolute():
        test.skipTest("absolute OPENSSL required for the TLS registry control")
    root, registry, consumer, subject = map(Path, (root, registry, consumer, subject))
    tls = root / "registry-tls"
    tls.mkdir(mode=0o700)

    def generate(*args):
        result = subprocess.run(
            [openssl, *map(str, args)],
            cwd=tls,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
            timeout=30,
        )
        test.assertEqual(
            result.returncode,
            0,
            "openssl failed while preparing disposable TLS material",
        )

    # The test authority and leaf exist only in the caller's private scratch.
    generate(
        "req",
        "-x509",
        "-newkey",
        "rsa:2048",
        "-nodes",
        "-keyout",
        "ca.key",
        "-out",
        "ca.pem",
        "-days",
        "2",
        "-subj",
        "/CN=SEMAPRAX test CA",
        "-addext",
        "basicConstraints=critical,CA:TRUE",
        "-addext",
        "keyUsage=critical,keyCertSign,cRLSign",
    )
    generate(
        "req",
        "-newkey",
        "rsa:2048",
        "-nodes",
        "-keyout",
        "leaf.key",
        "-out",
        "leaf.csr",
        "-subj",
        "/CN=127.0.0.1",
    )
    (tls / "leaf.ext").write_text(
        "subjectAltName=IP:127.0.0.1\nbasicConstraints=critical,CA:FALSE\nextendedKeyUsage=serverAuth\n"
    )
    generate(
        "x509",
        "-req",
        "-in",
        "leaf.csr",
        "-CA",
        "ca.pem",
        "-CAkey",
        "ca.key",
        "-CAcreateserial",
        "-out",
        "leaf.pem",
        "-days",
        "2",
        "-extfile",
        "leaf.ext",
    )
    generate("x509", "-in", "ca.pem", "-outform", "DER", "-out", "root.der")
    generate(
        "req",
        "-x509",
        "-newkey",
        "rsa:2048",
        "-nodes",
        "-keyout",
        "other.key",
        "-out",
        "other.pem",
        "-days",
        "2",
        "-subj",
        "/CN=other test CA",
        "-addext",
        "basicConstraints=critical,CA:TRUE",
        "-addext",
        "keyUsage=critical,keyCertSign,cRLSign",
    )
    generate("x509", "-in", "other.pem", "-outform", "DER", "-out", "other.der")

    object_name = hashlib.sha256(subject.read_bytes()).hexdigest() + ".json"
    matches = list(registry.rglob(object_name))
    test.assertEqual(len(matches), 1)
    object_path = "/" + matches[0].relative_to(registry).as_posix()
    payloads = {
        "/index.json": (registry / "index.json").read_bytes(),
        object_path: subject.read_bytes(),
    }
    received = []
    mode = {"value": "normal", "credential": False}

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            if (
                self.headers.get("Authorization")
                or self.headers.get("Proxy-Authorization")
                or self.headers.get("Cookie")
            ):
                mode["credential"] = True
                self.send_error(403)
                return
            received.append(self.path)
            if mode["value"] == "redirect":
                self.send_response(302)
                self.send_header("Location", "/unexpected")
                self.end_headers()
                return
            if self.path not in payloads:
                self.send_error(404)
                return
            body = payloads[self.path]
            if mode["value"] == "digest" and self.path == object_path:
                body = body[:-1] + b" "
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    server.daemon_threads = True
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(tls / "leaf.pem", tls / "leaf.key")
    server.socket = context.wrap_socket(server.socket, server_side=True)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    base = f"https://127.0.0.1:{server.server_port}"
    trust = tls / "root.der"
    good = (
        "--registry",
        base,
        "--pin",
        pin,
        "--at",
        "1500",
        "--ca-der",
        trust,
        "--allow-network",
    )
    original = {
        p.relative_to(consumer): p.read_bytes()
        for p in consumer.rglob("*")
        if p.is_file()
    }
    try:
        found = json.loads(run("package", "search", "vendor", *good).stdout)
        test.assertTrue(
            any(
                row["package"] == "vendor.math" and row["version"] == "1.0.0"
                for row in found["packages"]
            )
        )
        test.assertEqual(received, ["/index.json"])
        received.clear()
        installed = root / "tls-installed"
        run(
            "package",
            "install",
            consumer,
            "vendor.math@1.0.0",
            "--out",
            installed,
            *good,
        )
        test.assertEqual(received, ["/index.json", object_path])
        test.assertEqual(
            (installed / "semaprax.lock").read_bytes(),
            (root / "installed-one/semaprax.lock").read_bytes(),
        )

        received.clear()
        denied = root / "tls-denied"
        run(
            "package",
            "install",
            consumer,
            "vendor.math@1.0.0",
            "--out",
            denied,
            "--registry",
            base,
            "--pin",
            pin,
            "--at",
            "1500",
            "--ca-der",
            trust,
            success=False,
        )
        test.assertEqual(received, [])
        test.assertFalse(denied.exists())
        run(
            "package",
            "install",
            consumer,
            "vendor.math@1.0.0",
            "--out",
            denied,
            "--registry",
            base,
            "--pin",
            pin,
            "--at",
            "1500",
            "--ca-der",
            tls / "other.der",
            "--allow-network",
            success=False,
        )
        test.assertFalse(denied.exists())
        test.assertEqual(received, [])

        # Default public roots must remain independent of private CA selection.
        run(
            "package",
            "search",
            "vendor",
            "--registry",
            base,
            "--pin",
            pin,
            "--at",
            "1500",
            "--allow-network",
            success=False,
        )
        test.assertEqual(received, [])
        mode["value"] = "redirect"
        run(
            "package",
            "install",
            consumer,
            "vendor.math@1.0.0",
            "--out",
            denied,
            *good,
            success=False,
        )
        test.assertEqual(received, ["/index.json"])
        test.assertFalse(denied.exists())
        received.clear()
        mode["value"] = "digest"
        run(
            "package",
            "install",
            consumer,
            "vendor.math@1.0.0",
            "--out",
            denied,
            *good,
            success=False,
        )
        test.assertEqual(received, ["/index.json", object_path])
        test.assertFalse(denied.exists())
        received.clear()
        mode["value"] = "normal"
        run(
            "package",
            "install",
            consumer,
            "vendor.math@1.0.0",
            "--out",
            denied,
            "--registry",
            base,
            "--pin",
            pin,
            "--at",
            "2001",
            "--ca-der",
            trust,
            "--allow-network",
            success=False,
        )
        test.assertEqual(received, ["/index.json"])
        test.assertFalse(denied.exists())
        test.assertFalse(mode["credential"])
        test.assertEqual(
            {
                p.relative_to(consumer): p.read_bytes()
                for p in consumer.rglob("*")
                if p.is_file()
            },
            original,
        )
    finally:
        server.shutdown()
        server.server_close()
        thread.join(timeout=5)
