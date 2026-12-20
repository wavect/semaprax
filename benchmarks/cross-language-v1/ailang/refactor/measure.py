"""Compare multi-module rename and semantic-token probes over live LSP."""

import argparse
import base64
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import time
import statistics

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location(
    "modules_measure", HERE.parent / "modules/measure.py"
)
g = importlib.util.module_from_spec(spec)
spec.loader.exec_module(g)
n, e, m, r = g.n, g.e, g.m, g.r
require = g.require
ROOT = g.ROOT
sys.path.insert(0, str(ROOT / "scripts/editor_lsp"))
from positions import Index, TOKEN_LEGEND  # noqa: E402


def fixtures(language, padding=0):
    require(
        padding in (0, 32) and (language == "semaprax" or padding == 0),
        "invalid fixture",
    )
    result = []
    for provider, consumer in g.fixtures(language):
        extra = "".join(
            f'@id("lib.pad{i}") fn pad{i}() -> i64 {{ {i} }}\n' for i in range(padding)
        )
        result.append((provider + extra.encode(), consumer))
    return result


def workspace_edit(result, uris, sources, expected, *, require_versions):
    require(type(result) is dict, "invalid workspace edit")
    changes = result.get("documentChanges")
    if changes is None and not require_versions:
        raw = result.get("changes")
        require(type(raw) is dict, "unsupported workspace edit")
        changes = [
            {"textDocument": {"uri": uri}, "edits": edits} for uri, edits in raw.items()
        ]
    require(
        type(changes) is list and len(changes) == len(sources),
        "incomplete workspace edit",
    )
    seen, output, observed = set(), list(sources), []
    for change in changes:
        require(
            type(change) is dict
            and type(change.get("textDocument")) is dict
            and type(change.get("edits")) is list,
            "invalid document edit",
        )
        document = change["textDocument"]
        uri = document.get("uri")
        require(uri in uris and uri not in seen, "unknown or duplicate edited document")
        seen.add(uri)
        i = uris.index(uri)
        version = document.get("version")
        require(
            not require_versions or type(version) is int and version == 1,
            "unversioned or stale edit",
        )
        if version is not None:
            require(type(version) is int and version == 1, "stale edit")
        index = Index(sources[i], "utf-16")
        edits = []
        for edit in change["edits"]:
            require(
                type(edit) is dict
                and type(edit.get("newText")) is str
                and type(edit.get("range")) is dict,
                "invalid text edit",
            )
            a = index.offset(edit["range"]["start"])
            b = index.offset(edit["range"]["end"])
            require(0 <= a <= b <= len(sources[i]), "invalid edit range")
            edits.append((a, b, edit["newText"].encode()))
        edits.sort()
        require(
            all(
                edits[j - 1][1] <= edits[j][0] and edits[j - 1][0] < edits[j][0]
                for j in range(1, len(edits))
            ),
            "overlapping edit",
        )
        for a, b, text in reversed(edits):
            output[i] = output[i][:a] + text + output[i][b:]
        observed.append(
            dict(
                document=("provider", "consumer")[i],
                version=version,
                edits=[
                    dict(start=a, end=b, replacement=text.decode())
                    for a, b, text in edits
                ],
            )
        )
    require(
        tuple(output) == tuple(expected), "rename replay differs from expected source"
    )
    return sorted(observed, key=lambda x: x["document"])


def cli_validate(raw, sources, expected):
    require(raw.endswith(b"\n") and raw.count(b"\n") == 1, "CLI framing")
    doc = m.decode(raw)
    require(
        type(doc) is list
        and len(doc) == 6
        and doc[:1] == ["semaprax.module-rename.v1"]
        and doc[1] == [m.sha(v) for v in sources]
        and doc[2] == [m.sha(v) for v in expected]
        and doc[3:5] == ["lib.score", "estimate"]
        and type(doc[5]) is list,
        "CLI binding",
    )
    output = list(sources)
    previous = (-1, -1, -1)
    per_doc = {0: [], 1: []}
    for row in doc[5]:
        require(type(row) is list and len(row) == 4, "invalid CLI edit")
        i, a, b, text = row
        require(
            type(i) is int
            and i in (0, 1)
            and type(a) is int
            and type(b) is int
            and 0 <= a <= b <= len(sources[i])
            and type(text) is str
            and (i, a, b) > previous,
            "invalid CLI edit range",
        )
        require(not per_doc[i] or per_doc[i][-1][1] <= a, "overlapping CLI edits")
        per_doc[i].append((a, b, text.encode()))
        previous = (i, a, b)
    for i, edits in per_doc.items():
        for a, b, text in reversed(edits):
            output[i] = output[i][:a] + text + output[i][b:]
    require(tuple(output) == tuple(expected), "CLI replay mismatch")
    return doc


def packed_validate(raw, sources, expected, edits):
    def binding(group):
        data = m.wire([v.decode() for v in group])
        return (
            base64.urlsafe_b64encode(bytes.fromhex(m.sha(data)[7:]))
            .decode()
            .rstrip("=")
        )

    rows = [[d] + [a for doc, a, _, _ in edits if doc == d] for d in (0, 1)]
    wanted = [
        "semaprax.rename-offsets.v1",
        binding(sources),
        binding(expected),
        "lib.score",
        "estimate",
        5,
        rows,
    ]
    require(raw == m.wire(wanted) + b"\n", "packed plan drift")
    return wanted


def cli(compiler, work, sources, expected, counter):
    request = m.wire({"modules": [v.decode() for v in sources]}) + b"\n"
    command = [
        sys.executable,
        "-I",
        "-S",
        "-B",
        str(ROOT / "scripts/editor_lsp/module_rename.py"),
        "--direct-only",
        "--compiler",
        str(compiler),
        "--scratch",
        str(work),
        "--id",
        "lib.score",
        "--name",
        "estimate",
        "--max-bytes",
        "65536",
    ]
    rc, response = r.resident.invoke(command, request, work, 65536)
    require(rc == 0 and len(response) <= 65536, "CLI refused")
    doc = cli_validate(response, sources, expected)
    rc, packed = r.resident.invoke(command + ["--packed"], request, work, 65536)
    require(rc == 0, "packed CLI refused")
    packed_plan = packed_validate(packed, sources, expected, doc[5])
    return dict(
        request=m.cost(counter, request),
        response=m.cost(counter, response),
        response_base64=base64.b64encode(response).decode(),
        packed=m.cost(counter, packed),
        packed_plan=packed_plan,
        projection=doc,
        full_source_replay=[m.cost(counter, value) for value in expected],
        full_source_request=m.cost(
            counter, m.wire({"modules": [v.decode() for v in expected]}) + b"\n"
        ),
    )


def classify(reply, ident):
    require(
        type(reply) is dict
        and reply.get("jsonrpc") == "2.0"
        and type(reply.get("id")) is int
        and reply["id"] == ident,
        "invalid LSP reply",
    )
    if "error" in reply:
        error = reply["error"]
        require(
            type(error) is dict
            and type(error.get("code")) is int
            and "result" not in reply,
            "invalid LSP error",
        )
        return "error", error["code"]
    require("result" in reply, "missing LSP result")
    return ("null", None) if reply["result"] is None else ("result", None)


def advertised(capabilities):
    rename = capabilities.get("renameProvider")
    return dict(
        rename=bool(rename),
        prepare=type(rename) is dict and rename.get("prepareProvider") is True,
        semantic_tokens=bool(capabilities.get("semanticTokensProvider")),
    )


def lane(language, compiler, ailang, work, env, states):
    suffix = ".ail" if language == "ailang" else ".spx"
    paths = (work / ("helper" + suffix), work / ("probe" + suffix))
    uris = tuple(path.as_uri() for path in paths)
    require(all(not path.exists() for path in paths), "preexisting source")
    if language == "ailang":
        for path, data in zip(paths, states[0], strict=True):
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
            caps = {
                "general": {"positionEncodings": ["utf-16"]},
                "workspace": {"workspaceEdit": {"documentChanges": True}},
                "textDocument": {
                    "publishDiagnostics": {"versionSupport": True},
                    "rename": {"prepareSupport": True},
                    "semanticTokens": {
                        "requests": {"full": {"delta": True}},
                        "tokenTypes": TOKEN_LEGEND["tokenTypes"],
                        "tokenModifiers": TOKEN_LEGEND["tokenModifiers"],
                        "formats": ["relative"],
                    },
                },
            }
            params = {"processId": None, "rootUri": None, "capabilities": caps}
            if language == "semaprax":
                params["initializationOptions"] = {
                    "semapraxModules": list(uris),
                    "semapraxModuleProfile": "direct",
                }
            proto.send(dict(jsonrpc="2.0", id=1, method="initialize", params=params))
            init = proto.receive()
            e.response(init, 1)
            capabilities = init["result"]["capabilities"]
            require(
                capabilities.get("positionEncoding", "utf-16") == "utf-16",
                "encoding drift",
            )
            flags = advertised(capabilities)
            proto.send(dict(jsonrpc="2.0", method="initialized", params={}))
            diagnostics = []
            for i, data in enumerate(states[0]):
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
            _, _, calls = g.expected_sites(language, states[0], "score")
            position = calls[0]["range"]["start"]
            document = {"textDocument": {"uri": uris[1]}}
            operations = [
                (
                    "prepare",
                    "textDocument/prepareRename",
                    {**document, "position": position},
                ),
                (
                    "rename",
                    "textDocument/rename",
                    {**document, "position": position, "newName": "estimate"},
                ),
                ("semantic_tokens", "textDocument/semanticTokens/full", document),
            ]
            responses, timings, frames = {}, {}, {}
            for i, (name, method, params) in enumerate(operations):
                ident = 10 + i
                t0 = time.monotonic_ns()
                proto.send(dict(jsonrpc="2.0", id=ident, method=method, params=params))
                reply = proto.receive()
                timings[name] = time.monotonic_ns() - t0
                status, error = classify(reply, ident)
                summary = dict(status=status, error_code=error, advertised=flags[name])
                if name == "prepare" and status == "result":
                    value = reply["result"]
                    require(type(value) is dict, "invalid prepare result")
                    bounds = value.get("range", value)
                    require(bounds == calls[0]["range"], "prepare range drift")
                    summary["range"] = bounds
                elif name == "rename" and status == "result":
                    summary["edits"] = workspace_edit(
                        reply["result"],
                        uris,
                        states[0],
                        states[1],
                        require_versions=language == "semaprax",
                    )
                elif name == "semantic_tokens" and status == "result":
                    value = reply["result"]
                    require(
                        type(value) is dict
                        and type(value.get("data")) is list
                        and all(type(v) is int and v >= 0 for v in value["data"])
                        and len(value["data"]) % 5 == 0,
                        "invalid semantic tokens",
                    )
                    summary["count"] = len(value["data"]) // 5
                    summary["data_sha256"] = m.sha(m.wire(value["data"]))
                if language == "semaprax":
                    require(
                        status == "result" and flags[name],
                        "SEMAPRAX method unavailable",
                    )
                    if name == "semantic_tokens":
                        require(summary["count"] == 4, "incomplete semantic tokens")
                responses[name] = summary
                frames[name] = (proto.sent_wire[-1], proto.received_wire[-1])
            require(
                all(not p.exists() for p in paths)
                if language == "semaprax"
                else all(
                    p.read_bytes() == value
                    for p, value in zip(paths, states[0], strict=True)
                ),
                "source changed",
            )
            proto.send(dict(jsonrpc="2.0", id=99, method="shutdown", params=None))
            e.response(proto.receive(), 99)
            proto.send(dict(jsonrpc="2.0", method="exit", params=None))
            process.stdin.close()
            require(
                process.wait(timeout=e.TIMEOUT) == 0
                and not proto.buffer
                and not process.stdout.read(),
                "LSP exit drift",
            )
            stderr = process.stderr.read()
            require(
                len(stderr) <= e.LIMIT and (language == "ailang" or not stderr),
                "server stderr",
            )
            if language == "ailang":
                for path in paths:
                    path.unlink()
            return dict(
                advertised=flags,
                diagnostics=diagnostics,
                responses=responses,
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


def same_results(first, other):
    require(
        first["advertised"] == other["advertised"]
        and first["responses"] == other["responses"]
        and first["diagnostics"] == other["diagnostics"]
        and first["stderr_sha256"] == other["stderr_sha256"]
        and all(
            [m.sha(v) for v in first[k]] == [m.sha(v) for v in other[k]]
            for k in ("sent_wire", "received_wire")
        ),
        "LSP replay drift",
    )


def run(compiler, ailang, scratch):
    for path in (compiler, ailang):
        r.resident.regular(path)
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    files = dict(
        compiler=compiler,
        ailang=ailang,
        driver=Path(__file__).resolve(),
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
    configs = {
        "ailang": ("ailang", 0),
        "semaprax": ("semaprax", 0),
        "semaprax_padded": ("semaprax", 32),
    }
    sources = {key: fixtures(*config) for key, config in configs.items()}
    reference, timings, compact = {}, {}, {}
    with e.directory(scratch) as root:
        work = Path(root)
        env = {"HOME": root, "TMPDIR": root, "LC_ALL": "C", "GOMAXPROCS": "1"}
        names = list(configs)
        for i in range(2):
            for name in names[i:] + names[:i]:
                language, _ = configs[name]
                trial = lane(language, compiler, ailang, work, env, sources[name])
                if name in reference:
                    same_results(reference[name], trial)
                else:
                    reference[name] = trial
                timings.setdefault(name, []).append(trial["timings"])
        for name in ("semaprax", "semaprax_padded"):
            compact[name] = cli(compiler, work, *sources[name], counter)
    require(pins == {k: m.ladder.file_sha(v) for k, v in files.items()}, "tool drift")
    results = {}
    for name in configs:
        first = reference[name]
        results[name] = dict(
            source_sha256=[[m.sha(v) for v in state] for state in sources[name]],
            advertised=first["advertised"],
            observations=first["responses"],
            diagnostics=first["diagnostics"],
            stderr_sha256=first["stderr_sha256"],
            raw_ns=timings[name],
            median_ns={
                key: statistics.median(v[key] for v in timings[name])
                for key in ("prepare", "rename", "semantic_tokens")
            },
            traffic={
                key: n.traffic(counter, first[key])
                for key in ("sent_wire", "received_wire")
            },
            operations={
                key: dict(
                    request=m.cost(counter, pair[0]), response=m.cost(counter, pair[1])
                )
                for key, pair in first["frames"].items()
            },
        )
    return dict(
        schema="semaprax.editor-refactor.v1",
        tools=pins,
        tokenizers=identities,
        cases=results,
        compact=compact,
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
