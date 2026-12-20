"""Compare navigation across two checked modules and document snapshots."""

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
    "navigation", HERE.parent / "navigation/measure.py"
)
n = importlib.util.module_from_spec(spec)
spec.loader.exec_module(n)
e, m, r = n.e, n.m, n.r
require = n.require
ROOT = n.ROOT


def fixtures(language):
    require(language in ("ailang", "semaprax"), "unknown language")
    states = []
    for name in ("score", "estimate"):
        if language == "ailang":
            provider = (
                f"module helper\nexport pure func {name}(x: int) -> int {{ x }}\n"
            )
            consumer = (
                f"module probe\nimport helper ({name})\n"
                f"export pure func main() -> int {{ {name}(1) + {name}(2) }}\n"
            )
        else:
            provider = (
                f'module helper;\n@id("lib.score") fn {name}(x: i64) -> i64 {{ x }}\n'
            )
            consumer = (
                f'module probe;\nuse function @id("lib.score") from helper as {name};\n'
                f'@id("app.main") fn main() -> i64 {{ {name}(1) + {name}(2) }}\n'
            )
        states.append((provider.encode(), consumer.encode()))
    return states


def span(source, needle, name):
    require(source.count(needle) == 1, "ambiguous fixture location")
    offset = source.index(needle) + needle.index(name)
    return {
        "start": e.position(source, offset),
        "end": e.position(source, offset + len(name)),
    }


def expected_sites(language, state, name):
    provider, consumer = state
    symbol = name.encode()
    declaration = span(
        provider,
        b"fn " + symbol + b"(" if language == "semaprax" else b"func " + symbol + b"(",
        symbol,
    )
    first = span(consumer, symbol + b"(1)", symbol)
    second = span(consumer, symbol + b"(2)", symbol)
    alias = span(
        consumer,
        b"as " + symbol + b";" if language == "semaprax" else b"(" + symbol + b")",
        symbol,
    )
    decl = {"document": "provider", "range": declaration}
    uses = [{"document": "consumer", "range": bounds} for bounds in (first, second)]
    alias_loc = {"document": "consumer", "range": alias}
    return decl, alias_loc, uses


def locations(result, provider_uri, consumer_uri):
    if result is None:
        return []
    rows = result if type(result) is list else [result]
    require(len(rows) <= 1024, "location limit")
    out = []
    for row in rows:
        require(type(row) is dict, "invalid location")
        uri = row.get("uri", row.get("targetUri"))
        bounds = row.get("range", row.get("targetSelectionRange"))
        require(type(uri) is str and type(bounds) is dict, "invalid location")
        cleaned = {}
        for key in ("start", "end"):
            value = bounds.get(key)
            require(
                type(value) is dict
                and type(value.get("line")) is int
                and value["line"] >= 0
                and type(value.get("character")) is int
                and value["character"] >= 0,
                "invalid location range",
            )
            cleaned[key] = {"line": value["line"], "character": value["character"]}
        doc = (
            "provider"
            if uri == provider_uri
            else "consumer"
            if uri == consumer_uri
            else "other"
        )
        out.append({"document": doc, "range": cleaned})
    return out


def assess(result, kind, language, uris, state, name):
    decl, alias, calls = expected_sites(language, state, name)
    wanted = (
        [decl]
        if kind == "definition"
        else ([decl, alias, *calls] if language == "semaprax" else [decl, *calls])
    )
    actual = locations(result, *uris)
    remaining, missing = actual.copy(), []
    for item in wanted:
        if item in remaining:
            remaining.remove(item)
        else:
            missing.append(item)
    if language == "semaprax":
        require(not missing and not remaining, "incomplete SEMAPRAX navigation")
    return dict(
        actual=actual,
        expected=wanted,
        missing=missing,
        unexpected=remaining,
        alias_observed=alias in actual,
        exact=len(wanted) - len(missing),
        total=len(wanted),
    )


def diagnostic(message, uri, version, *, clean):
    require(
        type(message) is dict
        and message.get("jsonrpc") == "2.0"
        and message.get("method") == "textDocument/publishDiagnostics",
        "expected diagnostics",
    )
    params = message.get("params")
    require(
        type(params) is dict
        and params.get("uri") == uri
        and type(params.get("diagnostics")) is list,
        "invalid diagnostic publication",
    )
    rows = params["diagnostics"]
    require(
        all(
            type(row) is dict
            and type(row.get("severity", 1)) is int
            and row.get("severity", 1) in (1, 2, 3, 4)
            for row in rows
        ),
        "invalid diagnostic",
    )
    if clean:
        require(not rows, "unclean SEMAPRAX diagnostics")
    if version is not None:
        require(
            type(params.get("version")) is int and params["version"] == version,
            "stale diagnostic",
        )
    return dict(count=len(rows), severity=[row.get("severity", 1) for row in rows])


def lane(
    language,
    compiler,
    ailang,
    work,
    env,
    states,
    fresh=False,
    *,
    unsaved=False,
    short=False,
):
    suffix = ".ail" if language == "ailang" else ".spx"
    paths = (work / ("helper" + suffix), work / ("probe" + suffix))
    uris = ("mem:p", "mem:c") if short else tuple(path.as_uri() for path in paths)
    require(all(not p.exists() for p in paths), "preexisting source")
    initial = states[1] if fresh else states[0]
    if language == "ailang":
        for path, data in zip(paths, initial, strict=True):
            path.write_bytes(data)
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
            params = {
                "processId": None,
                "rootUri": None,
                "capabilities": {
                    "general": {"positionEncodings": ["utf-16"]},
                    "textDocument": {"publishDiagnostics": {"versionSupport": True}},
                },
            }
            if language == "semaprax":
                params["initializationOptions"] = {"semapraxModules": list(uris)}
            proto.send(dict(jsonrpc="2.0", id=1, method="initialize", params=params))
            initialized = proto.receive()
            e.response(initialized, 1)
            capabilities = initialized["result"]["capabilities"]
            require(
                capabilities.get("positionEncoding", "utf-16") == "utf-16",
                "encoding drift",
            )
            proto.send(dict(jsonrpc="2.0", method="initialized", params={}))
            diagnostics = []
            for i, data in enumerate(initial):
                proto.send(
                    dict(
                        jsonrpc="2.0",
                        method="textDocument/didOpen",
                        params={
                            "textDocument": {
                                "uri": uris[i],
                                "languageId": language,
                                "version": 1,
                                "text": data.decode(),
                            }
                        },
                    )
                )
                if language == "ailang" or i == 0:
                    diagnostics.append(
                        dict(
                            stage="open",
                            document=("provider", "consumer")[i],
                            **diagnostic(
                                proto.receive(),
                                uris[i],
                                1 if language == "semaprax" else None,
                                clean=False,
                            ),
                        )
                    )
                else:
                    for j in range(2):
                        diagnostics.append(
                            dict(
                                stage="complete",
                                document=("provider", "consumer")[j],
                                **diagnostic(proto.receive(), uris[j], 1, clean=True),
                            )
                        )
            observations, timings, query_frames = [], [], []

            def queries(state, state_name, version):
                _, _, calls = expected_sites(language, state, state_name)
                at = calls[0]["range"]["start"]
                result, measures = {}, {}
                for kind in ("definition", "references"):
                    answers, samples = [], []
                    for repeat in range(2):
                        params = {"textDocument": {"uri": uris[1]}, "position": at}
                        if kind == "references":
                            params["context"] = {"includeDeclaration": True}
                        ident = 10 + len(query_frames)
                        t0 = time.monotonic_ns()
                        proto.send(
                            dict(
                                jsonrpc="2.0",
                                id=ident,
                                method="textDocument/" + kind,
                                params=params,
                            )
                        )
                        reply = proto.receive()
                        samples.append(time.monotonic_ns() - t0)
                        unsupported = (
                            language == "ailang"
                            and reply.get("jsonrpc") == "2.0"
                            and reply.get("id") == ident
                            and type(reply.get("error")) is dict
                            and reply["error"].get("code") == -32601
                        )
                        if not unsupported:
                            e.response(reply, ident)
                        answer = assess(
                            None if unsupported else reply["result"],
                            kind,
                            language,
                            uris,
                            state,
                            state_name,
                        )
                        answer["unsupported"] = unsupported
                        answers.append(answer)
                        query_frames.append(
                            (proto.sent_wire[-1], proto.received_wire[-1])
                        )
                    require(answers[0] == answers[1], "navigation repeat drift")
                    result[kind], measures[kind] = answers[0], samples
                observations.append(result)
                timings.append(measures)

            queries(initial, "estimate" if fresh else "score", 1)
            if not fresh:
                for i, data in enumerate(states[1]):
                    if language == "ailang" and not unsaved:
                        paths[i].write_bytes(data)
                    proto.send(
                        dict(
                            jsonrpc="2.0",
                            method="textDocument/didChange",
                            params={
                                "textDocument": {"uri": uris[i], "version": 2},
                                "contentChanges": [{"text": data.decode()}],
                            },
                        )
                    )
                    if unsaved:
                        continue
                    if language == "ailang":
                        proto.send(
                            dict(
                                jsonrpc="2.0",
                                method="textDocument/didSave",
                                params={
                                    "textDocument": {"uri": uris[i]},
                                    "text": data.decode(),
                                },
                            )
                        )
                    diagnostics.append(
                        dict(
                            stage="change",
                            document=("provider", "consumer")[i],
                            **diagnostic(
                                proto.receive(),
                                uris[i],
                                2 if language == "semaprax" else None,
                                clean=language == "semaprax",
                            ),
                        )
                    )
                queries(states[1], "estimate", 2)
            require(
                all(not p.exists() for p in paths)
                if language == "semaprax"
                else all(
                    p.read_bytes() == data
                    for p, data in zip(
                        paths,
                        states[1] if not fresh and not unsaved else initial,
                        strict=True,
                    )
                ),
                "source drift",
            )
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
            require(
                len(stderr) <= e.LIMIT and (language == "ailang" or not stderr),
                "server stderr",
            )
            if language == "ailang":
                for path in paths:
                    path.unlink()
            return dict(
                observations=observations,
                diagnostics=diagnostics,
                timings=timings,
                wall_ns=elapsed,
                stderr_sha256=m.sha(stderr),
                query_frames=query_frames,
                sent_wire=proto.sent_wire,
                received_wire=proto.received_wire,
            )
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()


def replay(first, trial):
    require(
        first["observations"] == trial["observations"]
        and first["diagnostics"] == trial["diagnostics"]
        and first["stderr_sha256"] == trial["stderr_sha256"]
        and all(
            [m.sha(frame) for frame in first[k]] == [m.sha(frame) for frame in trial[k]]
            for k in ("sent_wire", "received_wire")
        ),
        "module replay drift",
    )


def run(compiler, ailang, scratch):
    for path in (compiler, ailang):
        r.resident.regular(path)
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    files = dict(
        compiler=compiler,
        ailang=ailang,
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
        reference=m.LADDER / "local.json",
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
        "actions",
        "formatting",
        "navigation",
        "compact",
        "outline",
        "relations",
        "highlighting",
        "modules",
        "group",
        "launch",
    ):
        files["server_" + name] = ROOT / "scripts/editor_lsp" / (name + ".py")
    pins = {k: m.ladder.file_sha(v) for k, v in files.items()}
    require(
        pins["ailang"]
        == json.loads(files["reference"].read_bytes())["tools"]["ailang"],
        "unexpected AILANG executable",
    )
    counter = m.TokenCounter()
    identities = [counter.identity(t) for t in m.PINNED_TOKENIZERS]
    require(
        all(t["package_version"] == "0.12.0" for t in identities)
        and identities
        == json.loads(files["token_reference"].read_bytes())["tokenizers"],
        "tokenizer identity drift",
    )
    states = {language: fixtures(language) for language in ("ailang", "semaprax")}
    reference, raw = {}, {}
    with e.directory(scratch) as root:
        work = Path(root)
        env = {"HOME": root, "TMPDIR": root, "LC_ALL": "C", "GOMAXPROCS": "1"}
        languages = ["ailang", "semaprax"]
        for i in range(4):
            for language in languages[i % 2 :] + languages[: i % 2]:
                modes = ["edited", "fresh"]
                if language == "ailang":
                    modes.append("unsaved")
                else:
                    modes.append("short")
                for mode in modes if i % 2 == 0 else reversed(modes):
                    key = language + "_" + mode
                    trial = lane(
                        language,
                        compiler,
                        ailang,
                        work,
                        env,
                        states[language],
                        fresh=mode == "fresh",
                        unsaved=mode == "unsaved",
                        short=mode == "short",
                    )
                    if key in reference:
                        replay(reference[key], trial)
                    else:
                        reference[key] = trial
                    raw.setdefault(key, []).append(
                        dict(timings=trial["timings"], wall_ns=trial["wall_ns"])
                    )
    require(pins == {k: m.ladder.file_sha(v) for k, v in files.items()}, "tool drift")
    results = {}
    for language in ("ailang", "semaprax"):
        edited, fresh = reference[language + "_edited"], reference[language + "_fresh"]
        phases = {}
        samples = [
            ("initial", edited, 0, language + "_edited"),
            ("changed", edited, 1, language + "_edited"),
            ("fresh_final", fresh, 0, language + "_fresh"),
        ]
        if language == "ailang":
            samples.append(
                ("unsaved", reference["ailang_unsaved"], 1, "ailang_unsaved")
            )
        else:
            short = reference["semaprax_short"]
            require(
                short["observations"] == edited["observations"]
                and short["diagnostics"] == edited["diagnostics"],
                "opaque URI behavior drift",
            )
            samples.append(("short", short, 1, "semaprax_short"))
        for label, item, index, key in samples:
            phases[label] = dict(
                observations=item["observations"][index],
                median_ns={
                    kind: [
                        statistics.median(
                            t["timings"][index][kind][j] for t in raw[key]
                        )
                        for j in range(2)
                    ]
                    for kind in ("definition", "references")
                },
            )
        sessions = {}
        captures = [
            ("edited", edited, language + "_edited"),
            ("fresh_final", fresh, language + "_fresh"),
        ]
        if language == "ailang":
            captures.append(("unsaved", reference["ailang_unsaved"], "ailang_unsaved"))
            require(
                reference["ailang_unsaved"]["observations"][0]
                == edited["observations"][0],
                "initial state drift",
            )
        else:
            captures.append(("short", short, "semaprax_short"))
        for label, item, key in captures:
            sessions[label] = dict(
                diagnostics=item["diagnostics"],
                stderr_sha256=item["stderr_sha256"],
                raw=raw[key],
                traffic={
                    direction: n.traffic(counter, item[direction])
                    for direction in ("sent_wire", "received_wire")
                },
                query_frames=[
                    dict(request=m.cost(counter, a), response=m.cost(counter, b))
                    for a, b in item["query_frames"]
                ],
            )
        results[language] = dict(
            source_sha256=[[m.sha(v) for v in state] for state in states[language]],
            phases=phases,
            sessions=sessions,
            changed_matches_fresh=edited["observations"][1] == fresh["observations"][0],
        )
    return dict(
        schema="semaprax.editor-modules-comparison.v1",
        tools=pins,
        tokenizers=identities,
        languages=results,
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
