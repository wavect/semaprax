"""Finite session-scope proofs. No task, backend or provider is invoked."""

import hashlib
import json
import os
from pathlib import Path
import selectors
import subprocess
import tempfile
import time

import flow_explore
import flow_source
from recording import _unique, digest, encode, require

SCHEMA = "semaprax.session-schedule.v1"
PROFILE = "unit-fifo-explicit-close.v1"
MAX_SOURCE = 65536
MAX_GRAPH = 1 << 20
MAX_RECORD = 1 << 19
MAX_STATES = 16384
MAX_STEPS = 262144


def bounded(path, limit):
    require(path.is_file(), "expected a regular file")
    with path.open("rb") as stream:
        raw = stream.read(limit + 1)
    require(len(raw) <= limit, "file exceeds byte limit")
    return raw


def fingerprint(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def graph_bytes(compiler, source, scratch):
    """Stream only a bounded graph from a trusted local compiler."""
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        path = Path(root) / "flow.spx"
        path.write_bytes(source)
        end = time.monotonic() + 30
        result = bytearray()
        with subprocess.Popen(
            [compiler, "graph", path], cwd=root,
            env={"LC_ALL": "C", "TMPDIR": root},
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
        ) as process:
            try:
                with selectors.DefaultSelector() as selector:
                    selector.register(process.stdout, selectors.EVENT_READ)
                    while True:
                        remaining = end - time.monotonic()
                        require(remaining > 0 and selector.select(remaining), "graph timeout")
                        block = os.read(process.stdout.fileno(), 65536)
                        if not block:
                            break
                        require(len(result) + len(block) <= MAX_GRAPH, "graph exceeds byte limit")
                        result.extend(block)
                require(process.wait(timeout=max(0, end - time.monotonic())) == 0,
                        "source refused by compiler graph")
            finally:
                if process.poll() is None:
                    process.kill()
                    process.wait()
        require(path.read_bytes() == source, "source snapshot changed")
        return bytes(result)


def checked_model(graph, raw):
    require(graph["schema"] == "semaprax.graph.v48" and graph["permits"] == []
            and graph["entrypoint"] == "flow.main", "expected a provider-free flow module")
    functions = [node for node in graph["nodes"] if node["kind"] == "function"]
    require(len(functions) == 1, "expected only a dummy entry function")
    entry = functions[0]
    require(entry["id"] == "flow.main" and entry["identity_origin"] == "explicit"
            and entry["return_type_id"] == "i64" and all(entry[key] == [] for key in
            ("params", "effects", "calls", "requires_graph", "ensures_graph")),
            "flow.main must be a closed function without contracts")
    body = entry["body"]
    require(body["kind"] == "block" and not body["statements"]
            and body["tail"]["kind"] == "int" and body["tail"]["value"] == "0",
            "flow.main must return literal zero")
    model = flow_source.derive(graph)
    for task in model["tasks"]:
        for op in task["ops"]:
            span = op["span"]
            start, end = span["start"], span["end"]
            require(0 <= start < end <= len(raw) and raw[start:end].startswith(b"on")
                    and span["line"] == raw.count(b"\n", 0, start) + 1,
                    "invalid transition location")
    return model


def prove(compiler, source, scratch, max_states, max_steps):
    require(1 <= max_states <= MAX_STATES and 1 <= max_steps <= MAX_STEPS,
            "invalid state or transition budget")
    raw = bounded(source, MAX_SOURCE)
    compiler = compiler.resolve(strict=True)
    identity = fingerprint(compiler)
    graph = json.loads(graph_bytes(compiler, raw, scratch.resolve(strict=True)),
                       object_pairs_hook=_unique)
    model = checked_model(graph, raw)
    require(identity == fingerprint(compiler) and raw == bounded(source, MAX_SOURCE),
            "source or compiler changed")
    verifier = {path.name: fingerprint(path) for path in
                map(Path, (__file__, flow_source.__file__, flow_explore.__file__))}
    domain = dict(data="unit", inputs=[], initial_queues="empty-open", fairness="none",
                  cancellation="optional-whole-scope", external_progress="unknown")
    bindings = dict(compiler=identity, source=digest(raw), graph=digest(encode(graph)),
                    model=digest(encode(model)), verifier=verifier, domain=domain)
    start = time.perf_counter_ns()
    report = flow_explore.explore(model, max_states, max_steps)
    elapsed = time.perf_counter_ns() - start
    require(report["verdict"] != "verified" or report["complete"], "incomplete proof")
    flow_explore.replay(model, report)
    trace = dict(schema=SCHEMA, profile=PROFILE, inputs=bindings, model=model,
                 limits=dict(states=max_states, steps=max_steps), report=report)
    trace["digest"] = digest(encode(trace))
    require(len(encode(trace)) <= MAX_RECORD, "receipt exceeds byte limit")
    return trace, elapsed


def execute(options):
    replaying = options.mode == "flow-replay"
    expected = bounded(options.trace, MAX_RECORD) if replaying else None
    trace, elapsed = prove(options.compiler, options.source, options.scratch,
                           options.max_states, options.max_steps)
    raw = encode(trace)
    if replaying:
        # Never accept a model, tool path, budget or witness supplied by a receipt.
        require(raw == expected, "stale or altered flow receipt")
    else:
        with options.trace.open("xb") as stream:
            stream.write(raw)
    return dict(trace["report"], replayed=replaying, exploration_ns=elapsed,
                receipt_bytes=len(raw), digest=trace["digest"])
