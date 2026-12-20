"""Measure checked, sequential editor feedback over LSP stdio."""

import argparse
import importlib.util
import json
import os
import re
from pathlib import Path
import select
import subprocess
import sys
from contextlib import contextmanager
import time
import statistics
import shutil

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
spec = importlib.util.spec_from_file_location(
    "feedback", HERE.parent / "feedback/measure.py"
)
f = importlib.util.module_from_spec(spec)
spec.loader.exec_module(f)
r, m = f.r, f.m
require = m.require
COUNT = 32
LIMIT = 1 << 20
TIMEOUT = 30


def position(data, offset):
    require(0 <= offset <= len(data), "invalid edit offset")
    prefix = data[:offset].decode("utf-8")
    line = prefix.count("\n")
    column = len(prefix.rsplit("\n", 1)[-1].encode("utf-16-le")) // 2
    return {"line": line, "character": column}


def incremental_changes(before, after):
    old = re.search(rb"score[0-9]+", before)
    new = re.search(rb"score[0-9]+", after)
    require(old is not None and new is not None, "missing workload name")
    old_name, new_name = old.group(), new.group()
    sites = [
        match.start() for match in re.finditer(re.escape(old_name) + rb"\(", before)
    ]
    require(len(sites) == 3, "unexpected name occurrences")
    argument = sites[1] + len(old_name) + 1
    old_arg = b"true" if before[argument:].startswith(b"true") else b"1"
    new_arg = b"1" if old_arg == b"true" else b"true"
    edits = [(i, i + len(old_name), new_name) for i in sites]
    edits.append((argument, argument + len(old_arg), new_arg))
    edits.sort(reverse=True)
    actual = before
    result = []
    for start, end, replacement in edits:
        result.append(
            {
                "range": {
                    "start": position(before, start),
                    "end": position(before, end),
                },
                "text": replacement.decode("utf-8"),
            }
        )
        actual = actual[:start] + replacement + actual[end:]
    require(actual == after, "incremental edit mismatch")
    return result


def requests(language, states, incremental=False, uri=None):
    require(
        language in ("ailang", "semaprax") and len(states) == COUNT, "invalid workload"
    )
    require(not incremental or language == "semaprax", "invalid incremental lane")
    uri = uri or ("file:///probe.ail" if language == "ailang" else "file:///probe.spx")
    sent = [
        dict(
            jsonrpc="2.0",
            id=1,
            method="initialize",
            params={
                "processId": None,
                "rootUri": None,
                "capabilities": {
                    "general": {"positionEncodings": ["utf-16"]},
                    "textDocument": {"publishDiagnostics": {"versionSupport": True}},
                },
            },
        ),
        dict(jsonrpc="2.0", method="initialized", params={}),
    ]
    updates = []
    for i, state in enumerate(states):
        text = state.decode("utf-8")
        if i == 0:
            change = dict(
                jsonrpc="2.0",
                method="textDocument/didOpen",
                params={
                    "textDocument": {
                        "uri": uri,
                        "languageId": language,
                        "version": 1,
                        "text": text,
                    }
                },
            )
        else:
            if incremental:
                contents = incremental_changes(states[i - 1], state)
            else:
                contents = [{"text": text}]
            change = dict(
                jsonrpc="2.0",
                method="textDocument/didChange",
                params={
                    "textDocument": {"uri": uri, "version": i + 1},
                    "contentChanges": contents,
                },
            )
        batch = [change]
        if language == "ailang" and i:
            batch.append(
                dict(
                    jsonrpc="2.0",
                    method="textDocument/didSave",
                    params={"textDocument": {"uri": uri}, "text": text},
                )
            )
        updates.append(batch)
    tail = [
        dict(jsonrpc="2.0", id=2, method="shutdown", params=None),
        dict(jsonrpc="2.0", method="exit", params=None),
    ]
    return uri, sent, updates, tail


def wire(body):
    data = m.wire(body)
    require(len(data) <= LIMIT, "request too large")
    return b"Content-Length: " + str(len(data)).encode() + b"\r\n\r\n" + data


def check_diagnostic(message, uri, state, index, language):
    require(
        type(message) is dict
        and message.get("jsonrpc") == "2.0"
        and message.get("method") == "textDocument/publishDiagnostics",
        "unexpected notification",
    )
    params = message.get("params")
    require(
        type(params) is dict
        and params.get("uri") == uri
        and type(params.get("diagnostics")) is list,
        "invalid diagnostics",
    )
    diagnostics = params["diagnostics"]
    require(
        all(
            type(row) is dict
            and (
                "severity" not in row
                or type(row["severity"]) is int
                and row["severity"] in (1, 2, 3, 4)
            )
            for row in diagnostics
        ),
        "invalid diagnostic row",
    )
    errors = [row for row in diagnostics if row.get("severity", 1) == 1]
    require(bool(errors) == bool(index % 2), "diagnostic status drift")
    if language == "semaprax":
        require(
            type(params.get("version")) is int and params["version"] == index + 1,
            "stale diagnostic version",
        )
        for row in diagnostics:
            data = row.get("data")
            require(
                type(data) is dict
                and data.get("source") == m.sha(state)
                and type(data.get("version")) is int
                and data["version"] == index + 1,
                "diagnostic source drift",
            )
    return diagnostics


class Protocol:
    def __init__(self, process):
        self.process = process
        self.buffer = bytearray()
        self.sent, self.received = [], []
        self.sent_wire, self.received_wire = [], []

    def send(self, body):
        frame = wire(body)
        require(self.process.stdin.write(frame) == len(frame), "short request")
        self.sent.append(body)
        self.sent_wire.append(frame)

    def read_more(self, deadline):
        left = deadline - time.monotonic()
        require(
            left > 0 and select.select([self.process.stdout], [], [], left)[0],
            "LSP timeout",
        )
        part = os.read(self.process.stdout.fileno(), 65536)
        require(
            part and len(self.buffer) + len(part) <= LIMIT + 8192, "LSP EOF or limit"
        )
        self.buffer.extend(part)

    def receive(self):
        deadline = time.monotonic() + TIMEOUT
        while b"\r\n\r\n" not in self.buffer:
            require(len(self.buffer) <= 8192, "LSP header limit")
            self.read_more(deadline)
        end = self.buffer.index(b"\r\n\r\n")
        require(end <= 8192, "LSP header limit")
        header = bytes(self.buffer[:end])
        fields = header.split(b"\r\n")
        lengths = []
        for field in fields:
            require(b":" in field, "invalid header")
            name, value = field.split(b":", 1)
            if name.lower() == b"content-length":
                value = value.strip()
                require(value.isdigit(), "invalid length")
                lengths.append(int(value))
        require(len(lengths) == 1 and 0 < lengths[0] <= LIMIT, "invalid content length")
        total = end + 4 + lengths[0]
        while len(self.buffer) < total:
            self.read_more(deadline)
        raw = bytes(self.buffer[:total])
        del self.buffer[:total]
        body = json.loads(
            raw[end + 4 :].decode("utf-8"),
            object_pairs_hook=m.ladder.unique,
            parse_constant=lambda _: (_ for _ in ()).throw(
                ValueError("invalid JSON constant")
            ),
        )
        require(type(body) is dict, "invalid JSON-RPC body")
        self.received.append(body)
        self.received_wire.append(raw)
        return body


def response(message, ident):
    require(
        message.get("jsonrpc") == "2.0"
        and type(message.get("id")) is int
        and message["id"] == ident
        and "result" in message
        and "error" not in message,
        "invalid response",
    )


def run_lane(lane, compiler, ailang, work, env, states, *, previous=None):
    language = "ailang" if lane in ("ailang", "save_cached") else "semaprax"
    target = work / ("probe.ail" if language == "ailang" else "probe.spx")
    uri, initial, updates, tail = requests(
        language, states, lane == "incremental", target.as_uri()
    )
    if lane == "save_cached":
        for batch in updates[1:]:
            del batch[1]["params"]["text"]
    target.write_bytes(states[0])
    argv = (
        [str(ailang), "lsp", "--stdio"]
        if language == "ailang"
        else [
            sys.executable,
            "-I",
            *([] if previous else ["-S"]),
            "-B",
            str(previous or ROOT / "scripts/editor_lsp/server.py"),
            *([] if previous else ["--prewarm"]),
            "--compiler",
            str(compiler),
            "--scratch",
            str(work),
        ]
    )
    wall_start = time.monotonic_ns()
    start = wall_start
    with subprocess.Popen(
        argv,
        cwd=work,
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        bufsize=0,
    ) as process:
        proto = Protocol(process)
        try:
            proto.send(initial[0])
            init = proto.receive()
            response(init, 1)
            require(
                type(init["result"]) is dict
                and type(init["result"].get("capabilities")) is dict
                and init["result"]["capabilities"].get("positionEncoding", "utf-16")
                == "utf-16",
                "unsupported position encoding",
            )
            sync = init["result"]["capabilities"]["textDocumentSync"]
            require(
                sync["openClose"] is True
                and sync["change"] == (1 if language == "ailang" else 2)
                and (language != "ailang" or sync["save"]["includeText"] is True),
                "sync capabilities",
            )
            proto.send(initial[1])
            times = []
            for i, (state, batch) in enumerate(zip(states, updates, strict=True)):
                if i:
                    if language == "ailang":
                        target.write_bytes(state)
                    start = time.monotonic_ns()
                for request in batch:
                    proto.send(request)
                message = proto.receive()
                times.append(time.monotonic_ns() - start)
                check_diagnostic(message, uri, state, i, language)
                require(
                    target.read_bytes()
                    == (state if language == "ailang" else states[0]),
                    "unexpected disk mutation",
                )
            proto.send(tail[0])
            response(proto.receive(), 2)
            proto.send(tail[1])
            process.stdin.close()
            require(
                process.wait(timeout=TIMEOUT) == 0
                and not proto.buffer
                and not process.stdout.read(),
                "LSP exit or trailing output",
            )
            elapsed = time.monotonic_ns() - wall_start
            stderr = process.stderr.read()
            if stderr:
                expected = (
                    f"WARNING MOD010 (temp-path): module 'probe' does not match canonical path '{str(target.with_suffix('')).lstrip('/')}'\n"
                    "  Auto-relaxed for temporary directory. For strict checking, move file outside temp directory.\n"
                ).encode()
                require(
                    language == "ailang" and stderr == expected,
                    "unexpected server stderr",
                )
            target.unlink()
            return (
                dict(
                    stderr=stderr,
                    sent=proto.sent,
                    received=proto.received,
                    sent_wire=proto.sent_wire,
                    received_wire=proto.received_wire,
                ),
                times,
                elapsed,
                proto.sent_wire,
                proto.received_wire,
            )
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()


@contextmanager
def directory(scratch):
    # A stable URI is required to reproduce every request and response hash.
    work = scratch / "editor-stdio"
    work.mkdir(mode=0o700)
    try:
        yield str(work)
    finally:
        # This directory was exclusively created above. AILANG leaves a
        # compilation cache under its private HOME, including on clean exit.
        shutil.rmtree(work)


def run(compiler, ailang, scratch):
    for path in (compiler, ailang):
        r.resident.regular(path)
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    files = dict(
        compiler=compiler,
        ailang=ailang,
        driver=Path(__file__).resolve(),
        feedback=Path(f.__file__),
        rename=Path(r.__file__),
        session=Path(m.__file__),
        server=ROOT / "scripts/editor_lsp/server.py",
        costs=HERE / "costs.py",
        prior=HERE.parent / "feedback/local.json",
        token_reference=HERE.parent / "transfer/local.json",
        tokenizer=ROOT / "scripts/token_measurement.py",
        tokens=HERE.parents[1] / "repair_context/common.py",
        counter=HERE.parents[1] / "kodo/measure_source.py",
        resident=Path(r.resident.__file__),
        edits=Path(r.edits.__file__),
        single=Path(r.edits.client.__file__),
        ladder=Path(m.ladder.__file__),
        python=Path(sys.executable),
        release_reference=m.LADDER / "local.json",
    )
    for module in (
        "session",
        "positions",
        "projection",
        "wire",
        "worker",
        "actions",
        "formatting",
        "navigation",
    ):
        files["server_" + module] = ROOT / "scripts/editor_lsp" / (module + ".py")
    pins = {k: m.ladder.file_sha(v) for k, v in files.items()}
    reference = json.loads((m.LADDER / "local.json").read_bytes())
    require(
        pins["ailang"] == reference["tools"]["ailang"], "unexpected AILANG executable"
    )
    spx, _ = f.history("semaprax")
    ail, _ = f.history("ailang")
    prior = json.loads((HERE.parent / "feedback/local.json").read_bytes())
    require(
        prior["source_sha256"]
        == {"ailang": [m.sha(s) for s in ail], "semaprax": [m.sha(s) for s in spx]},
        "prior source drift",
    )
    raw, totals, streams, hashes = {}, {}, {}, {}
    with directory(scratch) as root:
        work = Path(root)
        env = {"HOME": root, "TMPDIR": root, "LC_ALL": "C", "GOMAXPROCS": "1"}
        lanes = ["ailang", "semaprax", "incremental", "save_cached"]
        for repeat in range(len(lanes)):
            for lane in lanes[repeat:] + lanes[:repeat]:
                values, times, elapsed, sent_wire, received_wire = run_lane(
                    lane,
                    compiler,
                    ailang,
                    work,
                    env,
                    ail if lane in ("ailang", "save_cached") else spx,
                )
                identity = dict(
                    sent=[m.sha(v) for v in sent_wire],
                    received=[m.sha(v) for v in received_wire],
                )
                if lane in hashes:
                    require(
                        identity == hashes[lane] and values == streams[lane],
                        "LSP replay drift",
                    )
                else:
                    hashes[lane], streams[lane] = identity, values
                raw.setdefault(lane, []).append(times)
                totals.setdefault(lane, []).append(elapsed)
        spec = importlib.util.spec_from_file_location("editor_costs", files["costs"])
        costs = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(costs)
        require(
            streams["ailang"]["received_wire"]
            == streams["save_cached"]["received_wire"],
            "save diagnostic drift",
        )
        traffic = costs.measure(streams, compiler, work)
    require(pins == {k: m.ladder.file_sha(v) for k, v in files.items()}, "tool drift")
    return dict(
        schema="semaprax.editor-latency.v1",
        tools=pins,
        source_sha256={
            "ailang": [m.sha(v) for v in ail],
            "semaprax": [m.sha(v) for v in spx],
        },
        wire_sha256=hashes,
        wall_ns=raw,
        total_wall_ns=totals,
        median_first_ns={
            k: statistics.median(v[0] for v in trials) for k, trials in raw.items()
        },
        median_update_ns={
            k: [statistics.median(v[i] for v in trials) for i in range(1, COUNT)]
            for k, trials in raw.items()
        },
        traffic=traffic,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "ailang", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(
        json.dumps(
            run(args.compiler, args.ailang, args.scratch), sort_keys=True, indent=2
        )
    )
