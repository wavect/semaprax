"""Measure semantic-token full and delta traffic on a checked editor session."""

import argparse
import importlib.util
import json
from pathlib import Path
import re
import subprocess
import sys

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("navigation", HERE / "measure.py")
n = importlib.util.module_from_spec(spec)
spec.loader.exec_module(n)
e, m, r = n.e, n.m, n.r
require = n.require
ROOT = n.ROOT


def fixtures():
    before = r.source("semaprax", 32, "score", "1")
    old, new = b"score(1) + score(2)", b"score(1) + score(2) + score(3)"
    require(before.count(old) == 1, "unexpected fixture")
    return before, before.replace(old, new)


def token_data(value):
    require(
        type(value) is list
        and len(value) % 5 == 0
        and len(value) <= 184320
        and all(type(x) is int and x >= 0 for x in value),
        "invalid token data",
    )
    return value


def apply_delta(before, edits):
    token_data(before)
    require(type(edits) is list and len(edits) <= 36864, "invalid delta edits")
    previous_end, previous_start = 0, -1
    for edit in edits:
        require(
            type(edit) is dict
            and set(edit) <= {"start", "deleteCount", "data"}
            and {"start", "deleteCount"} <= set(edit),
            "invalid delta edit",
        )
        start, delete = edit["start"], edit["deleteCount"]
        require(
            type(start) is int
            and type(delete) is int
            and 0 <= previous_end <= start
            and previous_start < start
            and delete >= 0
            and start + delete <= len(before),
            "invalid delta bounds",
        )
        data = edit.get("data", [])
        require(
            type(data) is list and all(type(x) is int and x >= 0 for x in data),
            "invalid delta data",
        )
        previous_end, previous_start = start + delete, start
    after = before.copy()
    for edit in reversed(edits):
        start = edit["start"]
        after[start : start + edit["deleteCount"]] = edit.get("data", [])
    return token_data(after)


def validate_tokens(source, data, legend):
    token_data(data)
    require(
        type(legend) is dict
        and type(legend.get("tokenTypes")) is list
        and type(legend.get("tokenModifiers")) is list
        and legend["tokenTypes"].count("function") == 1
        and legend["tokenModifiers"].count("declaration") == 1,
        "invalid legend",
    )
    kind = legend["tokenTypes"].index("function")
    declaration = 1 << legend["tokenModifiers"].index("declaration")
    expected = []
    spans = []
    for match in re.finditer(rb"\bfn ([A-Za-z_][A-Za-z_0-9]*)\(", source):
        start, end = match.span(1)
        position = e.position(source, start)
        expected.append(
            (position["line"], position["character"], end - start, kind, declaration)
        )
        spans.append(start)
    for match in re.finditer(rb"\bscore\(", source):
        start = match.start()
        if start not in spans:
            position = e.position(source, start)
            expected.append((position["line"], position["character"], 5, kind, 0))
    expected.sort()
    require(len(spans) == 34 and len(expected) in (36, 37), "invalid source inventory")
    line = column = 0
    actual = []
    for i in range(0, len(data), 5):
        dl, dc, length, typ, mods = data[i : i + 5]
        line += dl
        column = dc if dl else column + dc
        require(
            length > 0 and typ < len(legend["tokenTypes"]), "invalid semantic token"
        )
        actual.append((line, column, length, typ, mods))
    require(actual == expected, "semantic token source mismatch")


def validate_results(source_before, source_after, legend, initial, same, delta, final):
    for value in (initial, same, delta, final):
        require(
            type(value) is dict
            and type(value.get("resultId")) is str
            and re.fullmatch(r"st1:[0-9a-f]{64}", value["resultId"]),
            "invalid result ID",
        )
    require(
        set(initial) == {"resultId", "data"}
        and set(final) == {"resultId", "data"}
        and set(same) == {"resultId", "edits"}
        and set(delta) == {"resultId", "edits"},
        "unexpected full or delta result",
    )
    validate_tokens(source_before, initial["data"], legend)
    validate_tokens(source_after, final["data"], legend)
    require(
        same["resultId"] == initial["resultId"]
        and same["edits"] == []
        and apply_delta(initial["data"], same["edits"]) == initial["data"],
        "unchanged delta drift",
    )
    require(
        delta["resultId"] == final["resultId"] != initial["resultId"]
        and delta["edits"]
        and apply_delta(initial["data"], delta["edits"]) == final["data"],
        "changed delta drift",
    )


def lane(compiler, work, env, sources):
    uri = (work / "probe.spx").as_uri()
    require(not (work / "probe.spx").exists(), "unexpected source file")
    argv = [
        sys.executable,
        "-I",
        "-S",
        "-B",
        str(ROOT / "scripts/editor_lsp/server.py"),
        "--prewarm",
        "--compiler",
        str(compiler),
        "--scratch",
        str(work),
    ]
    with subprocess.Popen(
        argv,
        cwd=work,
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        bufsize=0,
    ) as process:
        proto = e.Protocol(process)
        try:
            proto.send(
                dict(
                    jsonrpc="2.0",
                    id=1,
                    method="initialize",
                    params={
                        "processId": None,
                        "rootUri": None,
                        "capabilities": {
                            "general": {"positionEncodings": ["utf-16"]},
                            "textDocument": {
                                "publishDiagnostics": {"versionSupport": True},
                                "semanticTokens": {
                                    "requests": {
                                        "range": True,
                                        "full": {"delta": True},
                                    },
                                    "tokenTypes": [],
                                    "tokenModifiers": [],
                                    "formats": ["relative"],
                                },
                            },
                        },
                    },
                )
            )
            init = proto.receive()
            e.response(init, 1)
            capabilities = init["result"]["capabilities"]
            require(
                capabilities.get("positionEncoding", "utf-16") == "utf-16",
                "encoding drift",
            )
            provider = capabilities["semanticTokensProvider"]
            require(provider["full"]["delta"] is True, "delta unsupported")
            legend = provider["legend"]
            proto.send(dict(jsonrpc="2.0", method="initialized", params={}))
            proto.send(
                dict(
                    jsonrpc="2.0",
                    method="textDocument/didOpen",
                    params={
                        "textDocument": {
                            "uri": uri,
                            "languageId": "semaprax",
                            "version": 1,
                            "text": sources[0].decode(),
                        }
                    },
                )
            )
            n.o.diagnostic(proto.receive(), uri, 1, "semaprax")
            document = {"textDocument": {"uri": uri}}
            frames = []

            def request(ident, method, params):
                proto.send(dict(jsonrpc="2.0", id=ident, method=method, params=params))
                response = proto.receive()
                e.response(response, ident)
                frames.append((proto.sent_wire[-1], proto.received_wire[-1]))
                return response["result"]

            full = "textDocument/semanticTokens/full"
            delta_method = full + "/delta"
            initial = request(10, full, document)
            require(
                type(initial) is dict and type(initial.get("resultId")) is str,
                "invalid initial tokens",
            )
            same = request(
                11, delta_method, {**document, "previousResultId": initial["resultId"]}
            )
            proto.send(
                dict(
                    jsonrpc="2.0",
                    method="textDocument/didChange",
                    params={
                        "textDocument": {"uri": uri, "version": 2},
                        "contentChanges": [{"text": sources[1].decode()}],
                    },
                )
            )
            n.o.diagnostic(proto.receive(), uri, 2, "semaprax")
            changed = request(
                12, delta_method, {**document, "previousResultId": initial["resultId"]}
            )
            final = request(13, full, document)
            validate_results(*sources, legend, initial, same, changed, final)
            require(not (work / "probe.spx").exists(), "source file written")
            proto.send(dict(jsonrpc="2.0", id=99, method="shutdown", params=None))
            e.response(proto.receive(), 99)
            proto.send(dict(jsonrpc="2.0", method="exit", params=None))
            process.stdin.close()
            require(
                process.wait(timeout=e.TIMEOUT) == 0
                and not proto.buffer
                and not process.stdout.read()
                and not process.stderr.read(),
                "server exit drift",
            )
            return dict(
                legend=legend,
                initial=initial,
                unchanged=same,
                changed=changed,
                final=final,
                frames=frames,
                sent_wire=proto.sent_wire,
                received_wire=proto.received_wire,
            )
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()


def run(compiler, scratch):
    r.resident.regular(compiler)
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    files = dict(
        compiler=compiler,
        driver=Path(__file__).resolve(),
        navigation=Path(n.__file__),
        outline=Path(n.o.__file__),
        editor=Path(e.__file__),
        feedback=Path(e.f.__file__),
        rename=Path(r.__file__),
        session=Path(m.__file__),
        ladder=Path(m.ladder.__file__),
        resident=Path(r.resident.__file__),
        edits=Path(r.edits.__file__),
        client=Path(r.edits.client.__file__),
        python=Path(sys.executable),
        token_reference=HERE.parent / "transfer/local.json",
        counter=HERE.parents[1] / "kodo/measure_source.py",
        tokenizer=ROOT / "scripts/token_measurement.py",
        tokens=HERE.parents[1] / "repair_context/common.py",
    )
    for name in (
        "server",
        "session",
        "positions",
        "projection",
        "wire",
        "worker",
        "launch",
        "actions",
        "formatting",
        "navigation",
        "compact",
        "outline",
        "relations",
        "highlighting",
    ):
        files["server_" + name] = ROOT / "scripts/editor_lsp" / (name + ".py")
    pins = {k: m.ladder.file_sha(v) for k, v in files.items()}
    counter = m.TokenCounter()
    identities = [counter.identity(t) for t in m.PINNED_TOKENIZERS]
    require(
        all(t["package_version"] == "0.12.0" for t in identities)
        and identities
        == json.loads(files["token_reference"].read_bytes())["tokenizers"],
        "tokenizer identity drift",
    )
    sources = fixtures()
    with e.directory(scratch) as root:
        work = Path(root)
        env = {"HOME": root, "TMPDIR": root, "LC_ALL": "C", "GOMAXPROCS": "1"}
        result = lane(compiler, work, env, sources)
    require(pins == {k: m.ladder.file_sha(v) for k, v in files.items()}, "tool drift")
    names = ("initial_full", "unchanged_delta", "changed_delta", "final_full")
    charges = {}
    for name, (request, response) in zip(names, result["frames"], strict=True):
        a, b = m.cost(counter, request), m.cost(counter, response)
        charges[name] = dict(
            request=a,
            response=b,
            combined={key: a[key] + b[key] for key in ("bytes", *m.PINNED_TOKENIZERS)},
        )
    return dict(
        schema="semaprax.editor-token-delta.v1",
        tools=pins,
        tokenizers=identities,
        source_sha256=[m.sha(v) for v in sources],
        legend=result["legend"],
        results={
            key: result[key] for key in ("initial", "unchanged", "changed", "final")
        },
        traffic=charges,
        full_session={
            key: n.traffic(counter, result[key])
            for key in ("sent_wire", "received_wire")
        },
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(run(args.compiler, args.scratch), sort_keys=True, indent=2))
