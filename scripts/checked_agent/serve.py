#!/usr/bin/env python3
"""Explicit loopback-only A2A 1.0 HTTP+JSON subset for SEMAPRAX."""

import argparse
import hmac
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import re
import sys
import threading

sys.path.insert(0, str(Path(__file__).resolve().parent))
from executor import Executor
from tasks import Problem, Tasks

MEDIA = "application/a2a+json"


def card(base):
    return {
        "name": "SEMAPRAX arithmetic",
        "description": "Translate a two-integer request to a checked, interpreted program.",
        "version": "0.1.0",
        "supportedInterfaces": [{"protocolBinding": "HTTP+JSON", "protocolVersion": "1.0",
                                 "url": base}],
        "capabilities": {"streaming": False, "pushNotifications": False},
        "defaultInputModes": ["text/plain"],
        "defaultOutputModes": ["application/json"],
        "securitySchemes": {"local": {"httpAuthSecurityScheme": {"scheme": "Bearer"}}},
        "securityRequirements": [{"schemes": {"local": {"list": []}}}],
        "skills": [{"id": "checked-arithmetic", "name": "Arithmetic",
                    "description": "Use two integers in 0..9999 and message metadata "
                                   "allowRun=true and maxTokens=1..64.",
                    "tags": ["semaprax", "arithmetic"], "examples": ["Compute 6 times 7."]}],
    }


def unique(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError
    return result


def invalid_constant(_):
    raise ValueError


def decode(raw):
    try:
        return json.loads(raw.decode("utf-8"), object_pairs_hook=unique,
                          parse_constant=invalid_constant)
    except (ValueError, RecursionError):
        raise Problem(400, "invalid_json") from None


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def send_error(self, code, *args):
        self.reply(code, {"error": "invalid_request"})

    def reply(self, status, value):
        raw = json.dumps(value, allow_nan=False).encode()
        self.send_response_only(status)
        self.send_header("Content-Type", MEDIA if status == 200 and
                         self.path != "/.well-known/agent-card.json" else "application/json")
        if status == 401:
            self.send_header("WWW-Authenticate", "Bearer")
        self.send_header("Content-Length", str(len(raw)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(raw)
        self.close_connection = True

    def dispatch(self):
        server = self.server
        if (self.headers.get_all("Host") != [server.authority] or "Origin" in self.headers
                or "Transfer-Encoding" in self.headers or "Expect" in self.headers):
            raise Problem(400, "invalid_headers")
        if self.command == "GET" and self.path == "/.well-known/agent-card.json":
            return card(server.base)
        auth = self.headers.get_all("Authorization", [])
        tenant = None
        if len(auth) == 1 and auth[0].isascii():
            for name, token in server.tokens.items():
                if hmac.compare_digest(auth[0], "Bearer " + token):
                    tenant = name
        if tenant is None:
            raise Problem(401, "unauthorized")
        if self.headers.get_all("A2A-Version") != ["1.0"]:
            raise Problem(400, "version_required")
        if self.command == "POST":
            lengths = self.headers.get_all("Content-Length", [])
            if (self.headers.get_all("Content-Type") != [MEDIA] or len(lengths) != 1
                    or not re.fullmatch("[0-9]{1,5}", lengths[0]) or int(lengths[0]) > 8192):
                raise Problem(400, "invalid_body")
            raw = self.rfile.read(int(lengths[0]))
            if len(raw) != int(lengths[0]):
                raise Problem(400, "truncated_body")
            body = decode(raw)
            if self.path == "/message:send":
                return {"task": server.tasks.send(tenant, body)}
            if self.path == "/verify":
                if type(body) is not dict or set(body) != {"receipt"}:
                    raise Problem(400, "invalid_receipt")
                receipt = body["receipt"]
                if type(receipt) is not dict:
                    raise Problem(400, "invalid_receipt")
                try:
                    task = server.tasks.get(tenant, receipt.get("taskId"))
                except Problem:
                    raise Problem(400, "invalid_receipt") from None
                if not task.get("artifacts") or not server.executor.verify(tenant, receipt):
                    raise Problem(400, "invalid_receipt")
                return {"verified": True}
            if match := re.fullmatch(r"/tasks/([a-zA-Z0-9_-]+):cancel", self.path):
                if body != {}:
                    raise Problem(400, "invalid_cancel")
                return server.tasks.cancel(tenant, match[1])
        elif match := re.fullmatch(r"/tasks/([a-zA-Z0-9_-]+)", self.path):
            return server.tasks.get(tenant, match[1])
        raise Problem(404, "not_found")

    def do_GET(self):
        try:
            self.reply(200, self.dispatch())
        except Problem as error:
            self.reply(error.status, {"error": error.code})
        except (TimeoutError, InterruptedError):
            self.reply(503, {"error": "replay_unavailable"})
        except (ValueError, RecursionError):
            self.reply(400, {"error": "invalid_request"})
        except Exception:
            self.reply(500, {"error": "internal"})

    do_POST = do_GET


class Server(ThreadingHTTPServer):
    daemon_threads = False
    allow_reuse_address = False

    def __init__(self, executor, tokens):
        if (type(tokens) is not dict or not 1 <= len(tokens) <= 8
                or not all(re.fullmatch(r"[a-z]{1,16}", name)
                           and type(token) is str and re.fullmatch(r"[A-Za-z0-9_-]{43,96}", token)
                           for name, token in tokens.items())
                or len(set(tokens.values())) != len(tokens)):
            raise ValueError("supply distinct opaque credentials on stdin")
        super().__init__(("127.0.0.1", 0), Handler)
        self.slots = threading.BoundedSemaphore(8)
        self.tokens = dict(tokens)
        self.executor = executor
        self.authority = f"127.0.0.1:{self.server_port}"
        self.base = "http://" + self.authority
        self.tasks = Tasks(executor, quota=64)

    def process_request(self, request, address):
        if not self.slots.acquire(False):
            self.shutdown_request(request)
            return
        try:
            request.settimeout(5)
            super().process_request(request, address)
        except BaseException:
            self.slots.release()
            raise

    def process_request_thread(self, request, address):
        try:
            super().process_request_thread(request, address)
        finally:
            self.slots.release()

    def handle_error(self, request, client_address):
        pass  # Never log headers, bodies or subprocess errors.

    def server_close(self):
        if hasattr(self, "tasks"):
            self.tasks.close()
        super().server_close()


def options():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("compiler", "binary", "gguf", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    return parser.parse_args()


if __name__ == "__main__":
    args = options()
    tokens = decode(sys.stdin.buffer.readline(2048))
    with Server(Executor(**vars(args)), tokens) as server:
        print(server.base, flush=True)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            pass
