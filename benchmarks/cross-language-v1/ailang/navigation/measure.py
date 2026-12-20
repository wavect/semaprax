"""Compare warm definition and reference requests on paired editor snapshots."""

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
    "outline", HERE.parent / "outline/measure.py"
)
o = importlib.util.module_from_spec(spec)
spec.loader.exec_module(o)
e, m, r = o.e, o.m, o.r
require = o.require
ROOT = o.ROOT


def fixtures(language):
    require(language in ("ailang", "semaprax"), "unknown language")
    return [r.source(language, 0, name, "1") for name in ("score", "estimate")]


def sites(source, name):
    token = name.encode()
    offsets = [i for i in range(len(source)) if source.startswith(token + b"(", i)]
    require(len(offsets) == 3, "unexpected function sites")
    return [
        {"start": e.position(source, i), "end": e.position(source, i + len(token))}
        for i in offsets
    ]


def locations(result, uri):
    if result is None:
        return []
    rows = result if type(result) is list else [result]
    require(len(rows) <= 1024, "location limit")
    output = []
    for row in rows:
        require(type(row) is dict, "invalid location")
        target = row.get("uri", row.get("targetUri"))
        bounds = row.get("range", row.get("targetSelectionRange"))
        require(type(target) is str and type(bounds) is dict, "invalid location")
        for field in ("start", "end"):
            pos = bounds.get(field)
            require(
                type(pos) is dict
                and type(pos.get("line")) is int
                and pos["line"] >= 0
                and type(pos.get("character")) is int
                and pos["character"] >= 0,
                "invalid location range",
            )
        output.append(
            {
                "document": "same" if target == uri else "other",
                "range": {
                    key: {
                        "line": bounds[key]["line"],
                        "character": bounds[key]["character"],
                    }
                    for key in ("start", "end")
                },
            }
        )
    return output


def assess(result, uri, expected, language):
    actual = locations(result, uri)
    wanted = [{"document": "same", "range": span} for span in expected]
    unmatched = actual.copy()
    missing = []
    for item in wanted:
        if item in unmatched:
            unmatched.remove(item)
        else:
            missing.append(item)
    if language == "semaprax":
        require(not missing and not unmatched, "incomplete SEMAPRAX navigation")
    return dict(
        actual=actual,
        expected=wanted,
        missing=missing,
        unexpected=unmatched,
        exact=len(wanted) - len(missing),
        total=len(wanted),
    )


def lane(language, compiler, ailang, work, env, states):
    target = work / ("probe.ail" if language == "ailang" else "probe.spx")
    uri = target.as_uri()
    require(not target.exists(), "preexisting source")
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
    wall_start = time.monotonic_ns()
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
                                "publishDiagnostics": {"versionSupport": True}
                            },
                        },
                    },
                )
            )
            init = proto.receive()
            e.response(init, 1)
            require(
                type(init["result"]) is dict
                and type(init["result"].get("capabilities")) is dict
                and init["result"]["capabilities"].get("positionEncoding", "utf-16")
                == "utf-16",
                "unsupported position encoding",
            )
            proto.send(dict(jsonrpc="2.0", method="initialized", params={}))
            observed, times, query_frames = [], [], []
            for i, source in enumerate(states):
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
                                    "text": source.decode(),
                                }
                            },
                        )
                    )
                else:
                    if language == "ailang":
                        target.write_bytes(source)
                    proto.send(
                        dict(
                            jsonrpc="2.0",
                            method="textDocument/didChange",
                            params={
                                "textDocument": {"uri": uri, "version": 2},
                                "contentChanges": [{"text": source.decode()}],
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
                                    "text": source.decode(),
                                },
                            )
                        )
                o.diagnostic(proto.receive(), uri, i + 1, language)
                ranges = sites(source, "estimate" if len(states) == 1 or i else "score")
                stage, durations = {}, {}
                queries = (
                    ("definition", ranges[1]["start"], ranges[:1]),
                    ("references", ranges[0]["start"], ranges),
                    ("from_call", ranges[1]["start"], ranges),
                    ("uses_only", ranges[1]["start"], ranges[1:]),
                )
                for q, (kind, at, expected) in enumerate(queries):
                    samples, answers = [], []
                    for repeat in range(2):
                        params = {"textDocument": {"uri": uri}, "position": at}
                        if kind != "definition":
                            params["context"] = {
                                "includeDeclaration": kind != "uses_only"
                            }
                        request = dict(
                            jsonrpc="2.0",
                            id=10 + i * 8 + q * 2 + repeat,
                            method="textDocument/"
                            + ("definition" if kind == "definition" else "references"),
                            params=params,
                        )
                        start = time.monotonic_ns()
                        proto.send(request)
                        response = proto.receive()
                        samples.append(time.monotonic_ns() - start)
                        unsupported = (
                            language == "ailang"
                            and response.get("jsonrpc") == "2.0"
                            and response.get("id") == request["id"]
                            and type(response.get("error")) is dict
                            and response["error"].get("code") == -32601
                        )
                        if not unsupported:
                            e.response(response, request["id"])
                        answer = assess(
                            None if unsupported else response["result"],
                            uri,
                            expected,
                            language,
                        )
                        answer["unsupported"] = unsupported
                        answers.append(answer)
                        query_frames.append(
                            (proto.sent_wire[-1], proto.received_wire[-1])
                        )
                    require(answers[0] == answers[1], "navigation repeat drift")
                    stage[kind], durations[kind] = answers[0], samples
                observed.append(stage)
                times.append(durations)
                require(
                    not target.exists()
                    if language == "semaprax"
                    else target.read_bytes() == source,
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
            if language == "ailang":
                target.unlink()
            return dict(
                observed=observed,
                times=times,
                wall_ns=elapsed,
                query_frames=query_frames,
                sent_wire=proto.sent_wire,
                received_wire=proto.received_wire,
            )
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()


def traffic(counter, packets):
    costs = [m.cost(counter, packet) for packet in packets]
    return dict(
        messages=len(costs),
        frames=costs,
        totals={
            key: sum(cost[key] for cost in costs)
            for key in ("bytes", *m.PINNED_TOKENIZERS)
        },
    )


def check_replay(original, trial):
    require(
        trial["observed"] == original["observed"]
        and all(
            [m.sha(frame) for frame in trial[key]]
            == [m.sha(frame) for frame in original[key]]
            for key in ("sent_wire", "received_wire")
        ),
        "navigation replay drift",
    )


def run(compiler, ailang, scratch):
    for path in (compiler, ailang):
        r.resident.regular(path)
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    files = dict(
        compiler=compiler,
        ailang=ailang,
        driver=Path(__file__).resolve(),
        outline=Path(o.__file__),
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
    for module in (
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
                trial = lane(language, compiler, ailang, work, env, states[language])
                if language in reference:
                    check_replay(reference[language], trial)
                else:
                    reference[language] = trial
                raw.setdefault(language, []).append(
                    dict(times=trial["times"], wall_ns=trial["wall_ns"])
                )
        fresh = {}
        for language in languages:
            final = states[language][-1:]
            control = lane(language, compiler, ailang, work, env, final)
            check_replay(control, lane(language, compiler, ailang, work, env, final))
            last = reference[language]["observed"][-1]
            observed = control["observed"][0]
            agreement = {k: last[k] == observed[k] for k in observed}
            if language == "semaprax":
                require(
                    all(agreement.values()),
                    "fresh server disagrees with changed snapshot",
                )
            fresh[language] = dict(
                source_sha256=m.sha(final[0]),
                observations=observed,
                warm_matches_fresh=agreement,
                traffic={
                    key: traffic(counter, control[key])
                    for key in ("sent_wire", "received_wire")
                },
            )
    require(pins == {k: m.ladder.file_sha(v) for k, v in files.items()}, "tool drift")
    results = {}
    for language in ("ailang", "semaprax"):
        baseline = reference[language]
        results[language] = dict(
            source_sha256=[m.sha(v) for v in states[language]],
            fresh=fresh[language],
            observations=baseline["observed"],
            raw=raw[language],
            median_ns=[
                {
                    kind: [
                        statistics.median(t["times"][i][kind][j] for t in raw[language])
                        for j in range(2)
                    ]
                    for kind in ("definition", "references", "from_call", "uses_only")
                }
                for i in range(2)
            ],
            traffic={
                key: traffic(counter, baseline[key])
                for key in ("sent_wire", "received_wire")
            },
            query_frames=[
                dict(request=m.cost(counter, a), response=m.cost(counter, b))
                for a, b in baseline["query_frames"]
            ],
        )
    return dict(
        schema="semaprax.editor-navigation.v1",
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
