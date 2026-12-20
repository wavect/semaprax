"""Measure warm document outlines from two checked editor servers."""

import argparse
import importlib.util
import json
from pathlib import Path
import statistics
import subprocess
import sys
import time

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location(
    "editor", HERE.parent / "editor/measure.py"
)
e = importlib.util.module_from_spec(spec)
spec.loader.exec_module(e)
m, r = e.m, e.r
require = m.require
ROOT = e.ROOT


def fixtures(language):
    require(language in ("ailang", "semaprax"), "unknown language")
    states = []
    for name in ("score", "estimate"):
        if language == "ailang":
            value = (
                f"module probe\ntype Item = {{value: int, flag: bool}}\n"
                f"type Choice = Ready | Done\npure func {name}(x: int) -> int {{ x }}\n"
                f"export pure func main() -> int {{ {name}(1) }}\n"
            )
        else:
            value = (
                'module probe;\n@id("probe.item") record Item { '
                '@id("probe.item.value") value: i64, @id("probe.item.flag") flag: bool, }\n'
                '@id("probe.choice") variant Choice { @id("probe.choice.ready") Ready, '
                '@id("probe.choice.done") Done, }\n'
                f'@id("probe.score") fn {name}(x: i64) -> i64 {{ x }}\n'
                f'@id("app.main") fn main() -> i64 {{ {name}(1) }}\n'
            )
        states.append(value.encode())
    return states


def requested_names(index):
    return [
        "Item",
        "value",
        "flag",
        "Choice",
        "Ready",
        "Done",
        ("score", "estimate")[index],
        "main",
    ]


def observation(result, index):
    require(type(result) is list, "outline result is not a list")
    names = []

    def visit(rows, depth):
        require(depth <= 32 and type(rows) is list, "outline depth or children")
        for row in rows:
            require(
                type(row) is dict
                and type(row.get("name")) is str
                and row["name"]
                and type(row.get("kind")) is int,
                "invalid outline symbol",
            )
            names.append(row["name"])
            require(len(names) <= 4096, "outline limit")
            if "children" in row:
                visit(row["children"], depth + 1)

    visit(result, 0)
    expected = requested_names(index)
    hits = [name for name in expected if name in names]
    return dict(
        observed_names=names,
        expected_names=expected,
        hits=hits,
        misses=[name for name in expected if name not in names],
        matched=len(hits),
        expected=len(expected),
    )


def inspect_symbols(language, index, symbols):
    """Independent declaration locations for the two fixed ASCII fixtures."""
    names = requested_names(index)
    expected_ids = [
        "probe.item",
        "probe.item.value",
        "probe.item.flag",
        "probe.choice",
        "probe.choice.ready",
        "probe.choice.done",
        "probe.score",
        "app.main",
    ]
    source = fixtures(language)[index]
    seen, correct, misplaced = [], [], {}
    owners = {"value": "Item", "flag": "Item", "Ready": "Choice", "Done": "Choice"}

    def visit(items, parent=None):
        for row in items:
            name = row["name"]
            require(
                name in names and name not in seen and owners.get(name) == parent,
                "unknown, duplicate or unparented declaration",
            )
            seen.append(name)
            n = names.index(name)
            line = (1, 1, 1, 2, 2, 2, 3, 4)[n]
            text = source.decode().splitlines()[line]
            # Field names precede colons, function names precede parentheses.
            token = name + (":" if n in (1, 2) else "(" if n >= 6 else "")
            start = text.index(token)
            target = {
                "start": {"line": line, "character": start},
                "end": {"line": line, "character": start + len(name)},
            }
            selected = row["selectionRange"]
            if selected == target:
                correct.append(name)
            else:
                misplaced[name] = dict(expected=target, actual=selected)
            if language == "semaprax":
                require(
                    row.get("detail") == expected_ids[n]
                    and row["kind"] == (23, 8, 8, 10, 22, 22, 12, 12)[n]
                    and selected == target,
                    "declaration identity, kind or selection drift",
                )
                span = row["range"]
                require(
                    span["start"]["line"] == span["end"]["line"] == line
                    and 0 <= span["start"]["character"] <= start
                    and start + len(name) <= span["end"]["character"] <= len(text),
                    "declaration range drift",
                )
            visit(row.get("children", []), name)

    summary = observation(symbols, index)
    visit(symbols)
    if language == "semaprax":
        require(seen == names, "incomplete or reordered outline")
    else:
        require(
            seen == [names[6], "main", "Item", "Choice", "Ready", "Done"]
            and list(misplaced) == ["Ready"],
            "pinned comparison changed, inspect before reporting",
        )
    return dict(**summary, exact_selections=correct, misplaced=misplaced)


def check_result(language, doc):
    states = fixtures(language)
    require(
        doc["source_sha256"] == [m.sha(s) for s in states]
        and len(doc["observations"]) == 2,
        "fixture drift",
    )
    hashes = doc["wire_sha256"]
    require(
        len(hashes["received_wire"]) == 8
        and len(hashes["sent_wire"]) == (11 if language == "ailang" else 10)
        and len(doc["query_traffic"]) == 4,
        "unexpected message count",
    )
    for i, record in enumerate(doc["observations"]):
        require(
            record["selection"] == inspect_symbols(language, i, record["symbols"]),
            "selection drift",
        )
    for i, packet in enumerate(doc["query_traffic"]):
        reply = packet["response_wire"].encode()
        header, body = reply.split(b"\r\n\r\n", 1)
        require(
            header == f"Content-Length: {len(body)}".encode()
            and json.loads(body, object_pairs_hook=m.ladder.unique)
            == {
                "jsonrpc": "2.0",
                "id": 10 + i,
                "result": doc["observations"][i // 2]["symbols"],
            },
            "response drift",
        )
        require(
            packet["response_sha256"]
            == m.sha(reply)
            == hashes["received_wire"][(2, 3, 5, 6)[i]]
            == packet["response"]["sha256"]
            and packet["response"]["bytes"] == len(reply),
            "reply binding drift",
        )
        positions = (3, 4, 7, 8) if language == "ailang" else (3, 4, 6, 7)
        require(
            packet["request_sha256"]
            == hashes["sent_wire"][positions[i]]
            == packet["request"]["sha256"],
            "request binding drift",
        )
    raw = doc["raw"]
    require(
        len(raw) == 4
        and all(
            len(t["timings"]) == 2
            and all(
                len(row) == 2 and all(type(n) is int and n > 0 for n in row)
                for row in t["timings"]
            )
            and sum(map(sum, t["timings"])) <= t["elapsed"]
            for t in raw
        ),
        "invalid observations",
    )
    require(
        doc["median_ns"]
        == [
            [statistics.median(t["timings"][i][j] for t in raw) for j in range(2)]
            for i in range(2)
        ],
        "timing drift",
    )


def diagnostic(message, uri, version, language):
    require(
        message.get("jsonrpc") == "2.0"
        and message.get("method") == "textDocument/publishDiagnostics",
        "expected diagnostics",
    )
    params = message.get("params")
    require(
        type(params) is dict
        and params.get("uri") == uri
        and params.get("diagnostics") == [],
        "unclean diagnostics",
    )
    if language == "semaprax":
        require(
            type(params.get("version")) is int and params["version"] == version,
            "stale diagnostics",
        )


def lane(language, compiler, ailang, work, env, states):
    target = work / ("probe.ail" if language == "ailang" else "probe.spx")
    uri = target.as_uri()
    require(not target.exists(), "unexpected preexisting source")
    if language == "ailang":
        target.write_bytes(states[0])
    argv = (
        [str(ailang), "lsp", "--stdio"]
        if language == "ailang"
        else [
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
    )
    start = time.monotonic_ns()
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
                                "documentSymbol": {
                                    "hierarchicalDocumentSymbolSupport": True
                                },
                            },
                        },
                    },
                )
            )
            initialized = proto.receive()
            e.response(initialized, 1)
            require(
                type(initialized["result"]) is dict
                and type(initialized["result"].get("capabilities")) is dict
                and initialized["result"]["capabilities"].get(
                    "positionEncoding", "utf-16"
                )
                == "utf-16",
                "unsupported position encoding",
            )
            proto.send(dict(jsonrpc="2.0", method="initialized", params={}))
            timings, results, query_wires = [], [], []
            for i, state in enumerate(states):
                if i == 0:
                    proto.send(
                        dict(
                            jsonrpc="2.0",
                            method="textDocument/didOpen",
                            params={
                                "textDocument": {
                                    "uri": uri,
                                    "languageId": language,
                                    "version": 1,
                                    "text": state.decode(),
                                }
                            },
                        )
                    )
                else:
                    if language == "ailang":
                        target.write_bytes(state)
                    proto.send(
                        dict(
                            jsonrpc="2.0",
                            method="textDocument/didChange",
                            params={
                                "textDocument": {"uri": uri, "version": i + 1},
                                "contentChanges": [{"text": state.decode()}],
                            },
                        )
                    )
                    if language == "ailang":
                        proto.send(
                            dict(
                                jsonrpc="2.0",
                                method="textDocument/didSave",
                                params={
                                    "textDocument": {"uri": uri},
                                    "text": state.decode(),
                                },
                            )
                        )
                diagnostic(proto.receive(), uri, i + 1, language)
                samples, answers = [], []
                for j in range(2):
                    query = dict(
                        jsonrpc="2.0",
                        id=10 + i * 2 + j,
                        method="textDocument/documentSymbol",
                        params={"textDocument": {"uri": uri}},
                    )
                    t0 = time.monotonic_ns()
                    proto.send(query)
                    response = proto.receive()
                    samples.append(time.monotonic_ns() - t0)
                    e.response(response, query["id"])
                    observation(response["result"], i)
                    answers.append(response["result"])
                    query_wires.append((proto.sent_wire[-1], proto.received_wire[-1]))
                require(answers[0] == answers[1], "outline repeat drift")
                require(
                    not target.exists()
                    if language == "semaprax"
                    else target.read_bytes() == state,
                    "source drift",
                )
                timings.append(samples)
                results.append(answers[0])
            proto.send(dict(jsonrpc="2.0", id=99, method="shutdown", params=None))
            e.response(proto.receive(), 99)
            proto.send(dict(jsonrpc="2.0", method="exit", params=None))
            process.stdin.close()
            require(
                process.wait(timeout=e.TIMEOUT) == 0
                and not proto.buffer
                and not process.stdout.read(),
                "server exit or trailing output",
            )
            elapsed = time.monotonic_ns() - start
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
            if language == "ailang":
                target.unlink()
            return dict(
                results=results,
                timings=timings,
                elapsed=elapsed,
                query_wires=query_wires,
                sent_wire=proto.sent_wire,
                received_wire=proto.received_wire,
            )
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()


def run(compiler, ailang, scratch):
    for path in (compiler, ailang):
        r.resident.regular(path)
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    files = dict(
        compiler=compiler,
        ailang=ailang,
        driver=Path(__file__).resolve(),
        editor=Path(e.__file__),
        feedback=Path(e.f.__file__),
        rename=Path(r.__file__),
        session=Path(m.__file__),
        ladder=Path(m.ladder.__file__),
        compact=HERE / "compact.py",
        python=Path(sys.executable),
        reference=m.LADDER / "local.json",
        resident=Path(r.resident.__file__),
        edits=Path(r.edits.__file__),
        client=Path(r.edits.client.__file__),
        token_reference=HERE.parent / "transfer/local.json",
        counter=HERE.parents[1] / "kodo/measure_source.py",
        tokenizer=ROOT / "scripts/token_measurement.py",
        tokens=HERE.parents[1] / "repair_context/common.py",
    )
    for module in (
        "server",
        "session",
        "positions",
        "projection",
        "wire",
        "worker",
        "actions",
        "formatting",
        "navigation",
        "compact",
        "outline",
    ):
        files["server_" + module] = ROOT / "scripts/editor_lsp" / (module + ".py")
    pins = {k: m.ladder.file_sha(v) for k, v in files.items()}
    require(
        pins["ailang"]
        == json.loads(files["reference"].read_bytes())["tools"]["ailang"],
        "unexpected AILANG executable",
    )
    counter = m.TokenCounter()
    identities = [counter.identity(t) for t in m.PINNED_TOKENIZERS]
    require(
        all(t["package_version"] == "0.12.0" for t in identities), "tokenizer version"
    )
    require(
        identities == json.loads(files["token_reference"].read_bytes())["tokenizers"],
        "tokenizer identity drift",
    )
    states = {language: fixtures(language) for language in ("ailang", "semaprax")}
    raw, reference, hashes = {}, {}, {}
    with e.directory(scratch) as root:
        work = Path(root)
        env = {"HOME": root, "TMPDIR": root, "LC_ALL": "C", "GOMAXPROCS": "1"}
        languages = ["ailang", "semaprax"]
        for i in range(4):
            for language in languages[i % 2 :] + languages[: i % 2]:
                trial = lane(language, compiler, ailang, work, env, states[language])
                identity = {
                    field: [m.sha(v) for v in trial[field]]
                    for field in ("sent_wire", "received_wire")
                }
                if language in reference:
                    require(
                        identity == hashes[language]
                        and trial["results"] == reference[language]["results"],
                        "outline replay drift",
                    )
                else:
                    reference[language], hashes[language] = trial, identity
                raw.setdefault(language, []).append(
                    dict(timings=trial["timings"], elapsed=trial["elapsed"])
                )
        spec = importlib.util.spec_from_file_location(
            "outline_compact", files["compact"]
        )
        compact = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(compact)
        compact_rows = [
            compact.measure(compiler, work, state, counter)
            for state in states["semaprax"]
        ]
    require(pins == {k: m.ladder.file_sha(v) for k, v in files.items()}, "tool drift")
    results = {}
    for language in ("ailang", "semaprax"):
        baseline = reference[language]
        totals = {}
        for direction in ("sent_wire", "received_wire"):
            costs = [compact.charge(counter, packet) for packet in baseline[direction]]
            totals[direction] = dict(
                messages=len(costs),
                **{
                    key: sum(c[key] for c in costs)
                    for key in ("bytes", *m.PINNED_TOKENIZERS)
                },
            )
        results[language] = dict(
            total_traffic=totals,
            sources=[compact.charge(counter, v) for v in states[language]],
            source_sha256=[m.sha(v) for v in states[language]],
            observations=[
                dict(symbols=value, selection=inspect_symbols(language, i, value))
                for i, value in enumerate(baseline["results"])
            ],
            wire_sha256=hashes[language],
            query_traffic=[
                dict(
                    request_sha256=m.sha(a),
                    response_sha256=m.sha(b),
                    response_wire=b.decode("utf-8"),
                    request=compact.charge(counter, a),
                    response=compact.charge(counter, b),
                )
                for a, b in baseline["query_wires"]
            ],
            raw=raw[language],
            median_ns=[
                [
                    statistics.median(t["timings"][i][j] for t in raw[language])
                    for j in range(2)
                ]
                for i in range(2)
            ],
        )
        check_result(language, results[language])
    return dict(
        schema="semaprax.editor-outline.v1",
        tools=pins,
        tokenizers=identities,
        languages=results,
        compact=compact_rows,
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
