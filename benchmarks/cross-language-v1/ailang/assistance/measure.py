"""Compare checked signature, inlay and completion editor assistance."""

import argparse
import base64
import hashlib
import importlib.util
import json
from pathlib import Path
import statistics
import subprocess
import sys
import time

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location(
    "refactor", HERE.parent / "refactor/measure.py"
)
f = importlib.util.module_from_spec(spec)
spec.loader.exec_module(f)
g, n, e, m, r = f.g, f.n, f.e, f.m, f.r
require = f.require
ROOT = f.ROOT


def fixtures(language):
    require(language in ("ailang", "semaprax"), "unknown language")
    if language == "ailang":
        return (
            b"module probe\n"
            b"pure func compute(left: int, right: int) -> int { left + right }\n"
            b"pure func compare(left: int, right: int) -> int { left + right }\n"
            b"export pure func main() -> int { compute(1, 2) }\n",
        )
    return (
        b'module helper;\n@id("core.score") fn score(left: i64, right: i64) -> i64 { left + right }\n',
        b'module probe;\nuse function @id("core.score") from helper as compute;\n'
        b'@id("app.compare") fn compare(left: i64, right: i64) -> i64 { left + right }\n'
        b'@id("app.main") fn main() -> i64 { compute(1, 2) }\n',
    )


def positions(source):
    call = b"compute(1, 2)"
    require(source.count(call) == 1, "ambiguous call")
    start = source.index(call)

    def pos(i):
        return e.position(source, i)

    return dict(
        signature=pos(start + len(b"compute(1, ")),
        completion=pos(start + len(b"com")),
        replacement={"start": pos(start), "end": pos(start + len(b"compute"))},
        hints={"start": pos(start), "end": pos(start + len(call))},
        left=pos(start + len(b"compute(")),
        right=pos(start + len(b"compute(1, ")),
    )


def documentation(value):
    if type(value) is str:
        return value
    require(
        type(value) is dict
        and value.get("kind") == "plaintext"
        and type(value.get("value")) is str,
        "invalid documentation",
    )
    return value["value"]


def check_signature(value):
    require(
        type(value) is dict
        and type(value.get("activeSignature")) is int
        and value["activeSignature"] == 0
        and type(value.get("activeParameter")) is int
        and value["activeParameter"] == 1
        and type(value.get("signatures")) is list
        and len(value["signatures"]) == 1,
        "signature shape drift",
    )
    signature = value["signatures"][0]
    require(
        type(signature) is dict
        and signature.get("label") == "compute(left: i64, right: i64) -> i64"
        and "core.score" == documentation(signature.get("documentation"))
        and type(signature.get("parameters")) is list
        and [
            p.get("label") if type(p) is dict else None for p in signature["parameters"]
        ]
        == ["left: i64", "right: i64"],
        "signature content drift",
    )
    return dict(
        label=signature["label"],
        documentation=documentation(signature["documentation"]),
        parameters=[p["label"] for p in signature["parameters"]],
        active_parameter=1,
    )


def check_hints(value, points):
    require(type(value) is list and len(value) == 2, "inlay hint count drift")
    expected = [("left:", points["left"]), ("right:", points["right"])]
    for row, (label, position) in zip(value, expected, strict=True):
        require(
            type(row) is dict
            and row.get("label") == label
            and set(row) == {"label", "position", "kind", "paddingRight"}
            and row.get("position") == position
            and type(row.get("kind")) is int
            and row["kind"] == 2
            and row.get("paddingRight") is True,
            "inlay hint drift",
        )
    return [
        dict(label=label, position=position, kind=2, paddingRight=True)
        for label, position in expected
    ]


def check_completion(value, points):
    rows = (
        value
        if type(value) is list
        else value.get("items")
        if type(value) is dict
        else None
    )
    require(
        type(rows) is list and all(type(row) is dict for row in rows),
        "completion shape drift",
    )
    matches = [row for row in rows if row.get("label") == "compare"]
    require(len(rows) == len(matches) == 1, "missing alternative completion")
    item = matches[0]
    require(
        set(item) == {"label", "kind", "detail", "textEdit"}
        and type(item.get("kind")) is int
        and item["kind"] == 3
        and item.get("detail") == "app.compare"
        and type(item.get("textEdit")) is dict
        and set(item["textEdit"]) == {"range", "newText"}
        and item["textEdit"].get("range") == points["replacement"]
        and item["textEdit"].get("newText") == "compare",
        "completion edit drift",
    )
    return dict(
        label="compare",
        kind=3,
        detail="app.compare",
        textEdit=dict(range=points["replacement"], newText="compare"),
    )


def classify(reply, ident):
    require(
        type(reply) is dict
        and reply.get("jsonrpc") == "2.0"
        and type(reply.get("id")) is int
        and reply["id"] == ident,
        "invalid reply",
    )
    if "error" in reply:
        require(
            type(reply["error"]) is dict
            and type(reply["error"].get("code")) is int
            and "result" not in reply,
            "invalid error",
        )
        return "error", reply["error"]["code"]
    require("result" in reply, "missing result")
    return ("null", None) if reply["result"] is None else ("result", None)


def advertised(capabilities):
    def supported(key):
        value = capabilities.get(key)
        return value is True or type(value) is dict

    return {
        "signature": supported("signatureHelpProvider"),
        "hints": supported("inlayHintProvider"),
        "completion": supported("completionProvider"),
    }


def lane(language, compiler, ailang, work, env, sources):
    paths = (
        [work / "probe.ail"]
        if language == "ailang"
        else [work / "helper.spx", work / "probe.spx"]
    )
    uris = [p.as_uri() for p in paths]
    require(all(not p.exists() for p in paths), "preexisting source")
    if language == "ailang":
        paths[0].write_bytes(sources[0])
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
            capabilities = {
                "general": {"positionEncodings": ["utf-16"]},
                "textDocument": {
                    "publishDiagnostics": {"versionSupport": True},
                    "signatureHelp": {},
                    "inlayHint": {},
                    "completion": {},
                },
            }
            params = {"processId": None, "rootUri": None, "capabilities": capabilities}
            if language == "semaprax":
                params["initializationOptions"] = {"semapraxModules": uris}
            proto.send(dict(jsonrpc="2.0", id=1, method="initialize", params=params))
            init = proto.receive()
            e.response(init, 1)
            caps = init["result"]["capabilities"]
            require(
                caps.get("positionEncoding", "utf-16") == "utf-16", "encoding drift"
            )
            flags = advertised(caps)
            proto.send(dict(jsonrpc="2.0", method="initialized", params={}))
            diagnostics = []
            for i, data in enumerate(sources):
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
                        g.diagnostic(
                            proto.receive(),
                            uris[i],
                            1 if language == "semaprax" else None,
                            clean=False,
                        )
                    )
                else:
                    for j in range(2):
                        diagnostics.append(
                            g.diagnostic(proto.receive(), uris[j], 1, clean=True)
                        )
            points = positions(sources[-1])
            document = {"textDocument": {"uri": uris[-1]}}
            operations = [
                (
                    "signature",
                    "textDocument/signatureHelp",
                    {**document, "position": points["signature"]},
                ),
                (
                    "hints",
                    "textDocument/inlayHint",
                    {**document, "range": points["hints"]},
                ),
                (
                    "completion",
                    "textDocument/completion",
                    {**document, "position": points["completion"]},
                ),
            ]
            observations, timings, frames = {}, {}, {}
            for i, (name, method, parameters) in enumerate(operations):
                ident = 10 + i
                t0 = time.monotonic_ns()
                proto.send(
                    dict(jsonrpc="2.0", id=ident, method=method, params=parameters)
                )
                reply = proto.receive()
                timings[name] = time.monotonic_ns() - t0
                status, error = classify(reply, ident)
                summary = dict(advertised=flags[name], status=status, error_code=error)
                if status == "result":
                    value = reply["result"]
                    summary["result_sha256"] = m.sha(m.wire(value))
                    if language == "semaprax":
                        summary["checked"] = (
                            check_signature(value)
                            if name == "signature"
                            else check_hints(value, points)
                            if name == "hints"
                            else check_completion(value, points)
                        )
                    else:
                        if type(value) is list:
                            summary["item_count"] = len(value)
                        elif type(value) is dict:
                            key = {
                                "signature": "signatures",
                                "completion": "items",
                            }.get(name)
                            if key and type(value.get(key)) is list:
                                summary["item_count"] = len(value[key])
                if language == "semaprax":
                    require(status == "result", "SEMAPRAX assistance refused")
                observations[name] = summary
                frames[name] = (proto.sent_wire[-1], proto.received_wire[-1])
            require(
                all(not p.exists() for p in paths)
                if language == "semaprax"
                else paths[0].read_bytes() == sources[0],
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
            stderr = process.stderr.read()
            require(
                len(stderr) <= e.LIMIT and (language == "ailang" or not stderr),
                "server stderr",
            )
            if language == "ailang":
                paths[0].unlink()
            return dict(
                advertised=flags,
                diagnostics=diagnostics,
                observations=observations,
                timings=timings,
                frames=frames,
                sent_wire=proto.sent_wire,
                received_wire=proto.received_wire,
                stderr_sha256=m.sha(stderr),
            )
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()


def replay(first, trial):
    require(
        all(
            first[k] == trial[k]
            for k in ("advertised", "diagnostics", "observations", "stderr_sha256")
        )
        and all(
            [m.sha(v) for v in first[k]] == [m.sha(v) for v in trial[k]]
            for k in ("sent_wire", "received_wire")
        ),
        "assistance replay drift",
    )


def expected_context(sources, request, slots):
    """Derive exact spans from the fixture, independent of the adapter."""
    provider, consumer = sources
    ns = provider.index(b"fn score") + 3
    start = consumer.index(b"compute(1, 2)")
    binding = (
        base64.urlsafe_b64encode(hashlib.sha256(request).digest()).rstrip(b"=").decode()
    )
    return [
        "semaprax.call-context.v1",
        binding,
        [["core.score", 0, ns, ns + 5, [["left", "i64"], ["right", "i64"]], "i64"]],
        [
            [
                1,
                start,
                start + 7,
                "compute",
                start + 7,
                start + 12,
                [start + 8, start + 11],
                0,
            ]
        ],
        [[0, i] for i in slots],
    ]


def contexts(compiler, work, sources, counter):
    command = [
        sys.executable,
        "-I",
        "-S",
        "-B",
        str(ROOT / "scripts/editor_lsp/call_context.py"),
        "--compiler",
        str(compiler),
        "--scratch",
        str(work),
        "--max-bytes",
        "4096",
    ]
    start = sources[1].index(b"compute(1, 2)")
    results = {}
    for name, slots in (("first", [0]), ("second", [1]), ("batch", [0, 1])):
        request = (
            m.wire(
                {
                    "modules": [s.decode() for s in sources],
                    "queries": [[1, start + (8, 11)[i]] for i in slots],
                }
            )
            + b"\n"
        )
        rc, response = r.resident.invoke(command, request, work, 4096)
        require(rc == 0, "argument context refused")
        expected = expected_context(sources, request, slots)
        require(response == m.wire(expected) + b"\n", "argument context mismatch")
        results[name] = dict(
            request=m.cost(counter, request),
            response=m.cost(counter, response),
            value=expected,
        )
    return results


def run(compiler, ailang, scratch):
    for path in (compiler, ailang):
        r.resident.regular(path)
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    files = dict(
        compiler=compiler,
        ailang=ailang,
        driver=Path(__file__).resolve(),
        refactor=Path(f.__file__),
        modules_driver=Path(g.__file__),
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
        "module_context",
        "module_rename",
        "module_tokens",
        "launch",
        "module_completion",
        "module_signatures",
        "call_context",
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
    sources = {language: fixtures(language) for language in ("ailang", "semaprax")}
    first, raw = {}, {}
    with e.directory(scratch) as root:
        work = Path(root)
        env = {"HOME": root, "TMPDIR": root, "LC_ALL": "C", "GOMAXPROCS": "1"}
        languages = ["ailang", "semaprax"]
        for i in range(2):
            for language in languages[i:] + languages[:i]:
                trial = lane(language, compiler, ailang, work, env, sources[language])
                if language in first:
                    replay(first[language], trial)
                else:
                    first[language] = trial
                raw.setdefault(language, []).append(trial["timings"])
        context = contexts(compiler, work, sources["semaprax"], counter)
    require(pins == {k: m.ladder.file_sha(v) for k, v in files.items()}, "tool drift")
    cases = {}
    for language in ("ailang", "semaprax"):
        item = first[language]
        cases[language] = dict(
            source_sha256=[m.sha(v) for v in sources[language]],
            advertised=item["advertised"],
            diagnostics=item["diagnostics"],
            observations=item["observations"],
            stderr_sha256=item["stderr_sha256"],
            raw_ns=raw[language],
            median_ns={
                key: statistics.median(v[key] for v in raw[language])
                for key in ("signature", "hints", "completion")
            },
            traffic={
                key: n.traffic(counter, item[key])
                for key in ("sent_wire", "received_wire")
            },
            operations={
                key: dict(
                    request=m.cost(counter, pair[0]), response=m.cost(counter, pair[1])
                )
                for key, pair in item["frames"].items()
            },
        )
    return dict(
        schema="semaprax.editor-assistance.v1",
        tools=pins,
        tokenizers=identities,
        cases=cases,
        context=context,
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
