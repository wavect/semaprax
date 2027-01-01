#!/usr/bin/env python3
"""Fixture and opt-in smoke for `semaprax-full source-live ... --local-model`.

The fixture serves a fake direct Ollama endpoint on 127.0.0.1 and drives the
given compiler against it. It is wire evidence, not evidence about any model.
A real model runs only with both --catalog and --logical-id; otherwise the
report says `untested`. This script never pulls, adopts or probes a model.
"""
from __future__ import annotations

import argparse
import copy
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import socketserver
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, HTTPServer

REPO = Path(__file__).resolve().parent.parent
RUST_FIXTURE = REPO / "crates/semaprax-toolchain/examples/fixtures/opencode_source_fixture.rs"
LOGICAL_ID = "fixture-local"
MODEL = "fixture-local:1b"
DIGEST = "a1" * 32
OTHER_DIGEST = "b2" * 32
CALL_SECONDS = 120
REAL_SECONDS = 300


class Failure(Exception):
    pass


def require(condition, message):
    if not condition:
        raise Failure(message)


def canonical(value) -> str:
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


# --- Checked Project -------------------------------------------------------

AGENT = """
@id("fixture.agent")
agent FixtureAgent {
    types {
        @id("fixture.agent.type.task") type task;
        @id("fixture.agent.type.state") type state;
        @id("fixture.agent.type.observation") type observation;
        @id("fixture.agent.type.proposal") type proposal;
        @id("fixture.agent.type.outcome") type outcome;
        @id("fixture.agent.type.result") type result;
    }
    operations {
        @id("fixture.agent.fn.initialize") fn initialize;
        @id("fixture.agent.fn.observe") fn observe;
        @id("fixture.agent.fn.propose") model fn propose;
        @id("fixture.agent.fn.authorize") fn authorize;
        @id("fixture.agent.fn.execute") effect fn execute;
        @id("fixture.agent.fn.reduce") fn reduce;
    }
    runtime_v1 { canonical_json @RUNTIME@; }
}
"""
EXPORTS = """
@id("fixture.export.payload")
record ExportPayload { @id("fixture.export.payload.bytes") bytes: Bytes, }
@id("fixture.export.build")
fn build(input: borrow Slice<u8>) -> ExportPayload { ExportPayload { bytes: bytes_copy(input) } }
"""
TESTS = 'module fixture.tests;\n@id("fixture.tests.main")\nfn main() -> i64 { 0 }\n'
MANIFEST = """schema = "semaprax.project.v11"
name = "fixture"
version = "1.0.0"
profile = "nested-owned-record-api.v1"
entry = "fixture.agent.lifecycle"
sources = ["src/app.spx", "src/tests.spx"]
web_exports = ["fixture.export.build"]
tests = ["fixture.tests"]
"""


def rust_constant(text, name):
    match = re.search(r'pub const %s: &str = r#"(.*?)"#;' % name, text, re.DOTALL)
    require(match, f"shared Rust fixture has no {name} constant")
    return match.group(1)


def write_project(compiler, root, env):
    """Same source transformation as source_live_cli/tests.rs."""
    text = RUST_FIXTURE.read_text(encoding="utf-8")
    source = rust_constant(text, "SOURCE")
    for unused in (
        '    @id("fixture.agent.type.observation.tag") tag: Bytes,\n',
        "    let tag = [79u8, 66u8];\n",
        "tag: bytes_copy(array_as_slice(tag)), ",
    ):
        require(source.count(unused) == 1, "shared Rust fixture source changed")
        source = source.replace(unused, "")
    # Slice the original bytes: re-encoding would reorder the definition.
    definition = rust_constant(text, "DEFINITION").rstrip()
    runtime = definition.split('"runtime_v1":', 1)[1]
    require(runtime.endswith("}"), "shared Rust fixture definition changed")
    agent = AGENT.replace("@RUNTIME@", json.dumps(runtime[:-1], ensure_ascii=False))
    (root / "src").mkdir(parents=True)
    (root / "src/app.spx").write_text(source + agent + EXPORTS, encoding="utf-8")
    (root / "src/tests.spx").write_text(TESTS, encoding="utf-8")
    manifest = root / "semaprax.toml"
    manifest.write_text(MANIFEST, encoding="utf-8")
    done = subprocess.run([compiler, "fmt", str(manifest)], env=env, capture_output=True,
                          stdin=subprocess.DEVNULL, timeout=CALL_SECONDS)
    require(done.returncode == 0, "fmt failed: " + done.stderr.decode(errors="replace")[-2000:])
    return manifest


# --- Adopted catalog -------------------------------------------------------

def build_catalog(url, model=MODEL, digest=DIGEST, logical_id=LOGICAL_ID):
    """Mirrors Catalog::to_json for one direct Ollama endpoint."""
    identity = {"kind": "digest", "value": digest}
    listing = canonical([{"name": model, "identity": identity}]).encode()
    catalog_digest = "sha256:" + hashlib.sha256(
        b"semaprax.harness-endpoint-catalog.v1\0" + listing).hexdigest()
    endpoint = {
        "id": "fixture", "kind": "ollama", "url": url, "credential_env": None,
        "probe_model": model, "returned_model": model,
        "models": [{"name": model, "identity": identity, "context_length": 32768,
                    "remote_host": None, "notes": ["ollama_capability:completion"]}],
        "probes": {"chat_completions": {"verdict": "supported", "evidence": "fixture"}},
        "ownership": {"semaprax_selects_logical_model": True, "gateway_balancing": "none",
                      "gateway_retries": "disabled", "gateway_fallbacks": "disabled",
                      "max_upstream_attempts": 1},
        "destinations": [], "disclosed": False, "catalog_digest": catalog_digest,
    }
    binding = {
        "id": logical_id, "endpoint_id": "fixture", "upstream_model": model,
        "protocol": "chat_completions",
        "capabilities": {"tools": False, "structured_output": False,
                         "streaming": False, "usage_reporting": False},
        "observed_model_identity": identity, "observed_returned_model": model,
        "observed_catalog_digest": catalog_digest, "destination": {"kind": "local"},
        "attempt_owner": "semaprax", "max_context": 32768, "strength_rank": 0,
    }
    return {"schema": "semaprax.harness-endpoints.v1",
            "endpoints": {"fixture": endpoint}, "bindings": {logical_id: binding}}


# --- Loopback endpoint -----------------------------------------------------

def proposal(prompt, budget="1", digest=None):
    match = re.search(r"\nproposal_schema_digest=([^\n]+)", prompt)
    require(match, "prompt has no proposal_schema_digest line")
    return json.dumps({
        "schema": "semaprax.agent-proposal.v1", "agent_id": "fixture.agent",
        "proposal_schema_digest": digest or match.group(1),
        "value": {"fields": {"fixture.agent.type.proposal.budget": budget,
                             "fixture.agent.type.proposal.urgent": False,
                             "fixture.agent.type.proposal.sequence": "1"}},
    }, separators=(",", ":")) + "\n"


def chat_reply(model, content):
    # No `usage` member: the journal must keep it unknown.
    return {"id": "chatcmpl-fixture", "object": "chat.completion", "created": 0, "model": model,
            "choices": [{"index": 0, "finish_reason": "stop",
                         "message": {"role": "assistant", "content": content}}]}


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def send(self, status, body, headers=()):
        raw = body if isinstance(body, bytes) else canonical(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(raw)))
        for name, value in headers:
            self.send_header(name, value)
        self.end_headers()
        self.wfile.write(raw)

    def handle_request(self):
        fake = self.server.fake
        fake.paths.append(f"{self.command} {self.path}")
        try:
            for name in ("Authorization", "Cookie", "Proxy-Authorization"):
                require(self.headers.get(name) is None, f"request carried {name}")
            length = int(self.headers.get("Content-Length") or 0)
            body = json.loads(self.rfile.read(length)) if length else None
            route = (self.command, self.path)
            if route == ("GET", "/api/tags"):
                self.send(200, {"models": fake.tags})
            elif route == ("POST", "/api/show"):
                require(body.get("model") == fake.model, "show named another model")
                self.send(200, fake.show)
            elif route == ("POST", "/v1/chat/completions"):
                self.chat(fake, body)
            else:
                raise Failure(f"unexpected request {route}")
        except OSError:
            pass  # The client was killed or closed the connection.
        except Exception as error:  # Surface handler faults in the main thread.
            fake.faults.append(f"{type(error).__name__}: {error}")
            self.close_connection = True

    do_GET = do_POST = handle_request

    def chat(self, fake, body):
        fake.chats += 1
        require(body.get("model") == fake.model, "chat named another model")
        require(body.get("stream") is False, "chat was not explicitly nonstreaming")
        require("tools" not in body, "chat offered tools")
        messages = body.get("messages")
        require(isinstance(messages, list) and len(messages) == 1
                and set(messages[0]) == {"role", "content"}
                and messages[0]["role"] == "user", "chat is not one user message")
        kinds = [row["kind"] for row in journal(fake.checkpoint)]
        require(kinds and kinds[-1] == "attempt_intent", "dispatch preceded its durable intent")
        fake.chat_seen.set()
        fake.answer(self, messages[0]["content"])


class LoopbackServer(socketserver.ThreadingMixIn, HTTPServer):
    daemon_threads = True

    def server_bind(self):  # HTTPServer's version performs a reverse lookup.
        socketserver.TCPServer.server_bind(self)
        self.server_name, self.server_port = self.server_address[:2]


class FakeOllama:
    def __init__(self, checkpoint, model=MODEL):
        self.model, self.checkpoint = model, checkpoint
        self.set_digest(DIGEST)
        self.show = {"capabilities": ["completion"], "details": {"family": "fixture"},
                     "model_info": {"general.architecture": "fixture",
                                    "fixture.context_length": 32768}}
        self.answer = lambda handler, prompt: handler.send(
            200, chat_reply(self.model, proposal(prompt)))
        self.paths, self.faults, self.chats = [], [], 0
        self.chat_seen, self.release = threading.Event(), threading.Event()

    def set_digest(self, digest):
        self.tags = [{"name": self.model, "model": self.model, "digest": digest, "size": 1}]

    def __enter__(self):
        self.server = LoopbackServer(("127.0.0.1", 0), Handler)
        self.server.fake = self
        self.url = f"http://127.0.0.1:{self.server.server_port}"
        threading.Thread(target=self.server.serve_forever, args=(0.02,), daemon=True).start()
        return self

    def __exit__(self, *_):
        self.release.set()
        self.server.shutdown()
        self.server.server_close()


# --- One compiler session --------------------------------------------------

def journal(checkpoint):
    path = checkpoint / "checkpoint.json"
    return json.loads(path.read_bytes())["entries"] if path.exists() else []


class Result:
    def __init__(self, code, stdout, stderr):
        self.code, self.stderr = code, stderr.decode(errors="replace")[-2000:]
        try:
            self.receipt = json.loads(stdout)
        except ValueError:
            self.receipt = None

    @property
    def complete(self):
        return self.code == 0 and bool(self.receipt) and self.receipt.get("status") == "complete"

    def __str__(self):
        status = self.receipt.get("status") if isinstance(self.receipt, dict) else None
        return f"exit={self.code} status={status} stderr={self.stderr!r}"


class Session:
    def __init__(self, suite, name):
        self.suite = suite
        self.root = suite.root / name
        self.root.mkdir()
        self.checkpoint = self.root / "checkpoint"
        self.task, self.read = self.root / "task.txt", self.root / "read.txt"
        self.task.write_bytes(b"alpha")
        self.read.write_bytes(b"observed")
        self.catalog = self.root / "endpoints.json"
        self.configure()

    def configure(self, **changes):
        config = {
            "schema": "semaprax.source-live-cli.config.v1", "manifest": str(self.suite.manifest),
            "source_path": "src/app.spx", "agent_id": "fixture.agent",
            "step_id": "fixture.agent.type.step", "task_path": str(self.task), "task_budget": 1,
            "read_path": str(self.read), "deadline_millis": 4_102_444_800_000, "ceiling": 3,
            "reservation_units": 1, "max_iterations": 2, "max_stages": 16,
            "max_steps_per_stage": 100, "max_total_steps": 5000, "response_limit": 4096,
        }
        config.update(changes)
        self.config = self.root / "config.json"
        self.config.write_text(canonical(config), encoding="utf-8")

    def adopt(self, catalog):
        self.catalog.write_text(canonical(catalog) + "\n", encoding="utf-8")

    def argv(self, verb, route=None, logical_id=LOGICAL_ID):
        if route is None:
            route = ["--local-model", str(self.catalog), logical_id, "--allow-loopback"]
        return [self.suite.compiler, "source-live", verb, str(self.config),
                str(self.checkpoint), *route]

    def call(self, verb, route=None, logical_id=LOGICAL_ID, timeout=CALL_SECONDS):
        done = subprocess.run(self.argv(verb, route, logical_id), env=self.suite.env,
                              stdin=subprocess.DEVNULL, capture_output=True, timeout=timeout)
        return Result(done.returncode, done.stdout, done.stderr)

    def kinds(self):
        return [row["kind"] for row in journal(self.checkpoint)]

    def require_no_effect(self, label):
        effects = [kind for kind in self.kinds() if kind.startswith("effect_")]
        require(not effects, f"{label}: journal records {effects}")


# --- Cases -----------------------------------------------------------------

class Suite:
    def __init__(self, compiler, root):
        self.compiler, self.root = compiler, root
        home = root / "home"
        home.mkdir()
        # A closed-port proxy: an implementation honouring it cannot pass.
        proxy = "http://127.0.0.1:9"
        self.env = {"HOME": str(home), "TMPDIR": str(home), "PATH": "/usr/bin:/bin",
                    "HTTP_PROXY": proxy, "http_proxy": proxy, "ALL_PROXY": proxy}
        self.manifest = write_project(compiler, root / "project", self.env)
        self.passed = []

    def ok(self, name):
        self.passed.append(name)
        print(f"ok {name}", file=sys.stderr)

    def success_and_resume(self):
        session = Session(self, "success")
        with FakeOllama(session.checkpoint) as fake:
            session.adopt(build_catalog(fake.url))
            first = session.call("run")
            require(not fake.faults, f"endpoint faults: {fake.faults}")
            require(first.complete, f"run did not complete: {first}")
            require(first.receipt["model_dispatches"] == 1
                    and first.receipt["effect_dispatches"] == 1, f"dispatch counts: {first.receipt}")
            require(fake.chats == 1, f"expected one chat, saw {fake.chats}")
            require("GET /api/tags" in fake.paths and "POST /api/show" in fake.paths,
                    "model identity was not revalidated")
            usage = [row for row in journal(session.checkpoint) if row["kind"] == "attempt_usage"]
            require(len(usage) == 1 and usage[0]["reported"] is None, f"usage invented: {usage}")
            self.ok("success")

            document = session.checkpoint / "checkpoint.json"
            before = document.read_bytes()

            def unchanged(label):
                require(fake.chats == 1, f"{label}: resume reissued inference")
                require(document.read_bytes() == before, f"{label}: resume changed the journal")

            replay = session.call("resume")
            require(replay.complete and replay.receipt["model_dispatches"] == 0
                    and replay.receipt["effect_dispatches"] == 0, f"terminal resume: {replay}")
            unchanged("terminal resume")
            self.ok("terminal_resume_without_dispatch")

            def refused(label, **call):
                result = session.call("resume", **call)
                require(result.code != 0, f"{label}: drifted resume was accepted: {result}")
                unchanged(label)
                self.ok(f"resume_drift_{label}")

            for label, path in (("task", session.task), ("read", session.read)):
                original = path.read_bytes()
                path.write_bytes(b"changed")
                refused(label)
                path.write_bytes(original)
            session.configure(max_total_steps=4999)
            refused("config")
            session.configure()
            session.adopt(build_catalog("http://127.0.0.1:9"))
            refused("endpoint")
            session.adopt(build_catalog(fake.url, logical_id="renamed"))
            refused("logical_id", logical_id="renamed")
            # Endpoint and catalog agree with each other, but not with the journal.
            fake.set_digest(OTHER_DIGEST)
            session.adopt(build_catalog(fake.url, digest=OTHER_DIGEST))
            refused("model_digest")
            fake.set_digest(DIGEST)
            session.adopt(build_catalog(fake.url))
            opencode = session.root / "opencode-scratch"
            opencode.mkdir()
            refused("provider_route", route=["--opencode", "/usr/bin/true",
                                             "--scratch", str(opencode)])
            require(session.call("resume").complete, "restored inputs no longer resume")
            unchanged("restored resume")

    def refused_before_inference(self):
        """(label, catalog edit, endpoint edit, config edit, contact allowed)."""
        endpoint = lambda c: c["endpoints"]["fixture"]
        binding = lambda c: c["bindings"][LOGICAL_ID]

        def url(value):
            return lambda c: endpoint(c).update(
                url=value.replace("PORT", endpoint(c)["url"].rsplit(":", 1)[1]))

        def remote_model(c):
            endpoint(c)["models"][0]["remote_host"] = "https://remote.invalid"

        def gateway_retry(c):
            endpoint(c)["ownership"].update(gateway_retries={"exact": 1}, max_upstream_attempts=2)
            binding(c)["attempt_owner"] = "gateway"

        static = [
            # 192.0.2.0/24 is reserved for documentation and is not routed.
            ("remote_url", url("http://192.0.2.1:PORT")),
            ("hostname_url", url("http://localhost:PORT")),
            ("url_prefix", url("http://127.0.0.1:PORT/v1")),
            ("url_userinfo", url("http://user@127.0.0.1:PORT")),
            ("remote_destination", lambda c: binding(c).update(
                destination={"kind": "remote", "origin": "remote.invalid"})),
            ("catalog_remote_host", remote_model),
            ("gateway_kind", lambda c: endpoint(c).update(kind="litellm")),
            ("gateway_retry", gateway_retry),
            ("credential", lambda c: endpoint(c).update(credential_env="FIXTURE_KEY")),
            ("protocol", lambda c: binding(c).update(protocol="responses")),
            ("protocol_unverified", lambda c: endpoint(c)["probes"]["chat_completions"].update(
                verdict="unverified")),
            ("unpinned_model", lambda c: binding(c).update(
                observed_model_identity={"kind": "unknown"})),
            ("missing_binding", lambda c: c["bindings"].clear()),
            ("catalog_schema", lambda c: c.update(schema="semaprax.harness-endpoints.v0")),
        ]
        live = [
            ("live_digest_drift", lambda f: f.set_digest(OTHER_DIGEST)),
            ("live_model_missing", lambda f: f.tags.clear()),
            ("live_model_duplicate", lambda f: f.tags.append(copy.deepcopy(f.tags[0]))),
            ("live_tags_remote", lambda f: f.tags[0].update(remote_host="https://remote.invalid")),
            ("live_show_remote", lambda f: f.show.update(remote_host="https://remote.invalid")),
        ]
        config = [("expired_deadline", {"deadline_millis": 1}), ("exhausted_budget", {"ceiling": 0})]
        keep = lambda _: None
        rows = [(name, edit, keep, {}, False) for name, edit in static]
        rows += [(name, keep, edit, {}, True) for name, edit in live]
        rows += [(name, keep, keep, edit, True) for name, edit in config]
        for name, edit_catalog, edit_server, changes, contact in rows:
            self.expect_no_inference(name, edit_catalog, edit_server, changes, contact)
        self.expect_no_inference("cloud_model", keep, keep, {}, True, model="fixture:1b-cloud")
        self.expect_no_inference("no_network_permission", keep, keep, {}, False, permit=False)

    def expect_no_inference(self, name, edit_catalog, edit_server, changes, contact,
                            model=MODEL, permit=True):
        session = Session(self, name)
        session.configure(**changes)
        with FakeOllama(session.checkpoint, model) as fake:
            catalog = build_catalog(fake.url, model)
            edit_catalog(catalog)
            session.adopt(catalog)
            edit_server(fake)
            route = None if permit else ["--local-model", str(session.catalog), LOGICAL_ID]
            result = session.call("run", route)
            require(not result.complete, f"{name}: run completed")
            require(fake.chats == 0, f"{name}: inference was dispatched")
            require(contact or not fake.paths, f"{name}: endpoint was contacted: {fake.paths}")
            require(not fake.faults, f"{name}: endpoint faults: {fake.faults}")
            session.require_no_effect(name)
        self.ok(f"refused_{name}")

    def bad_answers(self):
        """One dispatch, no effect, and no repeat on resume."""
        def text(make):
            return lambda h, p: h.send(200, chat_reply(MODEL, make(p)))

        def envelope(edit):
            def answer(handler, prompt):
                reply = chat_reply(MODEL, proposal(prompt))
                edit(reply)
                handler.send(200, reply)
            return answer

        def choice(**changes):
            return envelope(lambda r: r["choices"][0].update(changes))

        def message(**changes):
            return envelope(lambda r: r["choices"][0]["message"].update(changes))

        def drop(handler, _):
            handler.close_connection = True

        call = {"id": "c", "type": "function", "function": {"name": "x", "arguments": "{}"}}
        answers = {
            "prose": text(lambda p: "I cannot do that.\n"),
            "fenced": text(lambda p: f"```json\n{proposal(p)}```\n"),
            "missing_lf": text(lambda p: proposal(p)[:-1]),
            "trailing_text": text(lambda p: proposal(p) + "done\n"),
            "foreign_schema": text(lambda p: proposal(p, digest="sha256:" + "0" * 64)),
            "authorization_denied": text(lambda p: proposal(p, budget="9")),
            "oversized": text(lambda p: "x" * 8192 + "\n"),
            "truncated": choice(finish_reason="length"),
            "tool_call": message(tool_calls=[call]),
            "wrong_role": message(role="user"),
            "nontext_content": message(content=None),
            "two_choices": envelope(lambda r: r["choices"].append(copy.deepcopy(r["choices"][0]))),
            "other_model": envelope(lambda r: r.update(model="other:1b")),
            "not_json": lambda h, p: h.send(200, b"not json"),
            "server_error": lambda h, p: h.send(500, {"error": "fixture"}),
            "redirect": lambda h, p: h.send(307, {}, [("Location", "/redirected")]),
            "dropped": drop,
        }
        for name, answer in answers.items():
            session = Session(self, f"answer_{name}")
            session.configure(ceiling=1)
            with FakeOllama(session.checkpoint) as fake:
                fake.answer = answer
                session.adopt(build_catalog(fake.url))
                for verb in ("run", "resume"):
                    result = session.call(verb)
                    label = f"answer_{name}/{verb}"
                    require(not fake.faults, f"{label}: endpoint faults: {fake.faults}")
                    require(not result.complete, f"{label}: completed")
                    require(fake.chats == 1, f"{label}: {fake.chats} chats, expected 1: {result}")
                    session.require_no_effect(label)
                    if name == "dropped":
                        require(session.kinds()[-1] == "attempt_intent",
                                "lost provider reply must remain uncertain")
            self.ok(f"answer_{name}")

    def uncertain_attempt(self):
        """Kill the host mid-call; units remain, yet resume must not resend."""
        session = Session(self, "uncertain")
        with FakeOllama(session.checkpoint) as fake:
            fake.answer = lambda handler, prompt: fake.release.wait(CALL_SECONDS)
            session.adopt(build_catalog(fake.url))
            process = subprocess.Popen(session.argv("run"), env=self.env,
                                       stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                       stderr=subprocess.DEVNULL)
            try:
                seen = fake.chat_seen.wait(CALL_SECONDS)
            finally:
                process.kill()
                process.wait()
            fake.release.set()
            require(seen, f"no chat arrived; endpoint faults: {fake.faults}")
            require(session.kinds()[-1] == "attempt_intent", "interrupted attempt was settled")
            result = session.call("resume")
            require(result.code != 0, f"uncertain attempt resumed: {result}")
            require(fake.chats == 1, "uncertain attempt was reissued")
            require(not fake.faults, f"endpoint faults: {fake.faults}")
            require("attempt_settled" not in session.kinds(), "uncertain attempt became settled")
            session.require_no_effect("uncertain")
        self.ok("uncertain_attempt_not_reissued")

    def real(self, catalog_path, logical_id):
        catalog = json.loads(catalog_path.read_bytes())
        binding = catalog.get("bindings", {}).get(logical_id)
        require(binding, f"catalog has no logical model {logical_id!r}")
        report = {"logical_id": logical_id, "model": binding["upstream_model"],
                  "digest": binding["observed_model_identity"].get("value")}
        session = Session(self, "real")
        session.catalog = catalog_path
        session.configure(deadline_millis=int((time.time() + REAL_SECONDS) * 1000))
        first = session.call("run", logical_id=logical_id, timeout=REAL_SECONDS + 60)
        report["model_dispatches"] = session.kinds().count("attempt_intent")
        if not first.complete:
            return {**report, "status": "failed", "detail": str(first)}
        replay = session.call("resume", logical_id=logical_id)
        if not replay.complete or replay.receipt["model_dispatches"] != 0:
            return {**report, "status": "failed", "detail": f"resume: {replay}"}
        return {**report, "status": "passed"}


def arguments():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--compiler", type=Path, required=True, help="absolute semaprax-full")
    parser.add_argument("--scratch", type=Path, required=True, help="absolute existing directory")
    parser.add_argument("--catalog", type=Path, help="absolute adopted catalog (real model)")
    parser.add_argument("--logical-id", help="logical model in --catalog (real model)")
    options = parser.parse_args()
    if (options.catalog is None) != (options.logical_id is None):
        parser.error("--catalog and --logical-id must be given together")
    for name in ("compiler", "scratch", "catalog"):
        path = getattr(options, name)
        if path is not None and not path.is_absolute():
            parser.error(f"--{name} must be absolute")
    if not options.compiler.is_file():
        parser.error("--compiler is not a file")
    if not options.scratch.is_dir():
        parser.error("--scratch is not a directory")
    if options.catalog is not None and not options.catalog.is_file():
        parser.error("--catalog is not a file")
    return options


def main():
    options = arguments()
    # The checkpoint host refuses symlinked ancestors such as macOS /tmp.
    root = Path(tempfile.mkdtemp(prefix="source-live-local-", dir=options.scratch.resolve()))
    report = {"fixture": "failed", "passed": [], "real_local_model": {"status": "untested"}}
    try:
        suite = Suite(str(options.compiler), root)
        report["passed"] = suite.passed
        suite.success_and_resume()
        suite.refused_before_inference()
        suite.bad_answers()
        suite.uncertain_attempt()
        report["fixture"] = "passed"
        if options.catalog is not None:
            report["real_local_model"] = {"status": "failed"}
            report["real_local_model"] = suite.real(options.catalog, options.logical_id)
    except (Failure, OSError, ValueError, KeyError, subprocess.TimeoutExpired) as error:
        report["error"] = f"{type(error).__name__}: {error}"
    good = (report["fixture"] == "passed" and "error" not in report
            and report["real_local_model"]["status"] != "failed")
    if good:
        shutil.rmtree(root)
    else:
        report["retained"] = str(root)
    print(json.dumps(report, indent=2, sort_keys=True))
    return 0 if good else 1


if __name__ == "__main__":
    sys.exit(main())
