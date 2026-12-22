"""Replay the released SDK's debug bundle and matched text applications."""

import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib

sys.path.insert(0, str(Path(__file__).resolve().parent))
import execution as e  # noqa: E402

s = e.s
require = e.require
PROJECT = e.ROOT / "examples/unicode-cursor-project"
DEMO = "examples/debug/apps/debug_minimal.aos"
GOLDEN = "examples/debug/golden/minimal.stdout.txt"
MESSAGE = "Aé🙂e\u0301é"
CASES = {
    "count": ("StringScalarLength { $ }", "count", "count(input)", len(MESSAGE)),
    "width": (
        "StringUtf8ByteCount { $ }",
        "width",
        "width(input)",
        len(MESSAGE.encode()),
    ),
    "octet": (
        "BytesAt { BytesFromUtf8String { $ } Lit(value=3) }",
        "byte_at",
        "byte_at(input, 3)",
        MESSAGE.encode()[3],
    ),
    "repeat": (
        'StringFind { $ Lit(value="é") Lit(value=2) }',
        "find",
        "find(input, 2, 233)",
        MESSAGE.find("é", 2),
    ),
    "prefix": (
        "StringUtf8ByteCount { StringSlice { $ Lit(value=0) Lit(value=3) } }",
        "byte_offset",
        "byte_offset(input, 3)",
        len(MESSAGE[:3].encode()),
    ),
    "astral": (
        "StringScalarAt { $ Lit(value=2) }",
        "scalar_at",
        "scalar_at(input, 2)",
        ord(MESSAGE[2]),
    ),
    "past": (
        "StringScalarAt { $ Lit(value=6) }",
        "scalar_at",
        "scalar_at(input, 6)",
        -1,
    ),
}
UNSUPPORTED = 'Err#err1(code=RUN001 message="Build failed to emit app.aibc1 (unsupported expr kind: StringScalarAt)." nodeId=build)\n'
MODULAR = "CLI001: unknown command: debug\nOk#ok1(type=int value=2)\n"
ARTIFACTS = (
    "config.toml",
    "diagnostics.toml",
    "events.toml",
    "runtime_trace.log",
    "state_snapshots.toml",
    "syscalls.toml",
    "vm_trace.toml",
)
EXPORT = "unicode.app.probe"
WEB_SCRIPT = """import {readFileSync} from "node:fs";
import {instantiate} from "./web/semaprax.bindings.js";
const pkg = await instantiate(new Uint8Array(readFileSync("web/app.wasm")));
const n = pkg.call("unicode.app.probe", new TextEncoder().encode(process.argv[2]));
if (typeof n !== "bigint") throw Error("missing integer");
console.log(n.toString());
"""


def sources(name):
    aos, func, expr, _ = CASES[name]
    operation = aos.replace("$", f'Lit(value="{MESSAGE}")')
    ai = (
        """Program {
  Export(name=start)
  Let(name=start) {
    Fn(params=args) {
      Block { Return { %s } }
    }
  }
}
"""
        % operation
    )
    sp = "module unicode.app;\n"
    if func:
        sp += f'use function @id("unicode.{func}") from unicode.cursor as {func};\n'
    sp += """
@id("unicode.app.probe")
fn probe(input: borrow Slice<u8>) -> i64
{
    %s
}

@id("unicode.app.main")
fn main() -> i64
{
    let text = [%s];
    probe(array_as_slice(text))
}
""" % (expr, ", ".join(f"{n}u8" for n in MESSAGE.encode()))
    return ai.encode(), sp.encode()


def bounded(path):
    require(
        path.is_file() and not path.is_symlink() and path.stat().st_size <= 65536,
        "invalid debug file",
    )
    return path.read_bytes()


def debug(args, sdk, work):
    work.mkdir()
    original = args.upstream / DEMO
    shutil.copyfile(original, work / "minimal.aos")
    golden = bounded(args.upstream / GOLDEN)
    base = e.sandbox(sdk, work)
    cmd = ["debug", "trace", "run", "minimal.aos", "--out"]
    modular = e.observation(
        [*base, sdk / "bin/ailang", *cmd, "modular"], work, 2, MODULAR
    )[0]
    require(not (work / "modular").exists(), "unexpected modular output")
    p = subprocess.run(
        [*base, sdk / "ailang", *cmd, "trace"],
        cwd=work,
        env=dict(PATH="/usr/bin:/bin", LC_ALL="C", HOME=str(work), TMPDIR=str(work)),
        input=b"",
        capture_output=True,
        timeout=30,
    )
    require(
        p.returncode == 0 and p.stdout == e.ai(0).encode() and len(p.stderr) < 65536,
        "unexpected debug result",
    )
    require(
        (work / "minimal.aos").read_bytes() == original.read_bytes(), "source drift"
    )
    root = work / "trace"
    require(
        sorted(x.name for x in root.iterdir()) == list(ARTIFACTS), "incomplete bundle"
    )

    def normalize(raw):
        data = raw.replace(str(sdk).encode(), b"<SDK>")
        require(str(work.parent).encode() not in data, "unexpected local path")
        return data

    raw = {n: normalize(bounded(root / n)) for n in ARTIFACTS}
    table = {
        n: tomllib.loads(v.decode()) for n, v in raw.items() if n.endswith(".toml")
    }
    cfg = table["config.toml"]
    diag = table["diagnostics.toml"]
    counters = table["state_snapshots.toml"]
    require(
        cfg["runtime_exe"] == "<SDK>/ailang"
        and cfg["status"] == "ok"
        and cfg["exit_code"] == 0
        and cfg["debug_mode"] == "off",
        "config drift",
    )
    require(
        diag["diagnostics"] == ["status=ok vm_code=AIVM000 pc=7"], "diagnostic drift"
    )
    peaks = {
        key: counters[key]
        for key in (
            "string_arena_high_water",
            "bytes_arena_high_water",
            "node_high_water",
        )
    }
    require(
        all(
            type(v) is int and v >= 0 and v == diag["memory"][k]
            for k, v in peaks.items()
        ),
        "inconsistent counters",
    )
    logs = normalize(p.stderr)
    require(
        raw["runtime_trace.log"] in logs and b"debug-run done rc=0" in logs,
        "missing runtime log",
    )
    events = {
        kind: table[name][kind]
        for name, kind in [
            ("events.toml", "events"),
            ("syscalls.toml", "syscalls"),
            ("vm_trace.toml", "trace"),
        ]
    }
    require(all(row == [] for row in events.values()), "structured trace changed")
    return dict(
        exit=p.returncode,
        stdout=p.stdout.decode(),
        modular=modular,
        golden=golden.decode(),
        matchesGolden=golden == p.stdout,
        mode=cfg["debug_mode"],
        counters=peaks,
        diagnostics=diag["diagnostics"],
        structured=events,
        stderr=logs.decode(),
        files={
            name: dict(bytes=len(data), sha256=s.digest(data))
            for name, data in raw.items()
        },
    )


def run_ai(args, sdk, work, name, raw):
    (work / "app.aos").write_bytes(raw)
    base = e.sandbox(sdk, work)
    cmd = [*base, sdk / "ailang", "build", "app.aos", "--no-cache", "--out", "out"]
    bytecode = work / "out/app.aibc1"
    if name in ("astral", "past"):
        denied = e.observation(cmd, work, 2, "", err=UNSUPPORTED)[0]
        require(not bytecode.exists(), "unexpected program")
        return dict(build=denied)
    build = e.observation(cmd, work, 0, 'Ok#ok1(type=string value="out/app.aibc1")\n')[
        0
    ]
    shutil.copyfile(bytecode, work / "app.aibc1")
    for source, dest in zip(
        e.PAYLOADS[4:], ("ai.wasm", "browser.wasm", "aivm.mjs"), strict=True
    ):
        shutil.copyfile(sdk / source, work / dest)
    shutil.copyfile(e.HERE / "invoke.mjs", work / "invoke.mjs")
    value = CASES[name][-1]
    result = {}
    for mode in ("nativeVM", "ai", "browser"):
        args2 = (
            [sdk / "bin/aivm-runtime", "run", "app.aibc1"]
            if mode == "nativeVM"
            else [
                args.node,
                "--disable-warning=ExperimentalWarning",
                "invoke.mjs",
                mode,
            ]
        )
        with bytecode.open("rb") as stream:
            result[mode] = e.observation(
                [*base, *args2],
                work,
                value % 256,
                e.ai(value),
                stdin=stream if mode == "ai" else None,
            )[0]
    require(s.pin(bytecode) == s.pin(work / "app.aibc1"), "bytecode drift")
    return dict(build=build, artifact=e.file_info(bytecode), runs=result)


def run_sp(args, work, name, raw):
    project = work / "app"
    project.mkdir()
    shutil.copytree(PROJECT / "src", project / "src")
    manifest = (PROJECT / "semaprax.toml").read_text()
    require(manifest.count("web = [") == 1, "manifest changed")
    (project / "semaprax.toml").write_text(
        manifest.replace("web = [", f'web = ["{EXPORT}", ')
    )
    path = project / "src/app.spx"
    path.write_bytes(raw)
    compiler = args.compiler

    def sp(*cmd):
        return s.invoke([compiler, *cmd], work)

    def query():
        return sp("query", "app", "--id", "unicode.app.", "--json")

    before = query()
    sp("fmt", "app")
    sp("fmt", "app", "--check")
    require(before == query() and path.read_bytes() == raw, "round-trip drift")
    graph = json.loads(before)
    checked = json.loads(sp("check", "app", "--json"))
    require(
        checked["status"] == "verified"
        and graph["project_revision"] == checked["revision"],
        "wrong project",
    )
    ids = {row["id"]: row["calls"] for row in graph["matches"]}
    target = CASES[name][1]
    require(
        set(ids) == {"unicode.app.main", EXPORT}
        and ids[EXPORT] == (["unicode." + target] if target else []),
        "unexpected graph",
    )
    (work / "web.mjs").write_text(WEB_SCRIPT)
    want = f"{CASES[name][-1]}\n"
    runs = dict(interpreter=e.observation([compiler, "run", "app"], work, 0, want)[0])
    sp("build", "app", "--target", "native", "-o", "native")
    runs["native"] = e.observation(["./native"], work, 0, want)[0]
    sp("build", "app", "--target", "web", "-o", "web")
    runs["web"] = e.observation([args.node, "web.mjs", MESSAGE], work, 0, want)[0]
    require(query() == before, "post-build drift")
    return dict(
        graph=graph["graph_revision"],
        revision=checked["revision"],
        calls=ids[EXPORT],
        runs=runs,
        artifacts={
            p: e.file_info(work / p)
            for p in ("native", "web/app.wasm", "web/semaprax.data-exports.json")
        },
    )


def pins(a):
    files = [
        Path(__file__),
        PROJECT / "semaprax.toml",
        *sorted((PROJECT / "src").glob("*.spx")),
    ]
    result = e.pins(a)
    for path in files:
        result["drivers"][str(path.relative_to(e.ROOT))] = s.pin(path)
    result["debug"] = {name: s.pin(a.upstream / name) for name in (DEMO, GOLDEN)}
    return result


def study(args):
    tools = pins(args)
    enc = {k: s.tiktoken.get_encoding(k) for k in s.ENCODINGS}
    cases = {}
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        base = Path(dest)
        with tarfile.open(args.archive) as ar:
            require(all(m.isfile() or m.isdir() for m in ar), "unexpected entry")
            ar.extractall(base, filter="data")
        sdk = base / s.RELEASE
        trace = debug(args, sdk, base / "debug")
        for name, (_, _, _, value) in CASES.items():
            work = base / name
            work.mkdir()
            ai, sp = sources(name)
            # Do not expose SEMAPRAX inputs or executable outputs to the SDK.
            aw = work / "sdk-run"
            aw.mkdir()
            cases[name] = dict(
                expected=value,
                source={
                    k: dict(text=v.decode(), **s.costs(v, enc))
                    for k, v in (("app.aos", ai), ("app.spx", sp))
                },
                ai=run_ai(args, sdk, aw, name, ai),
                semaprax=run_sp(args, work, name, sp),
            )
    require(tools == pins(args), "input drift")
    return dict(
        schema="semaprax.ailangcore-text.v1",
        message=MESSAGE,
        tools=tools,
        debug=trace,
        cases=cases,
    )


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for flag in ("node", "archive", "upstream", "compiler", "scratch", "verify"):
        parser.add_argument("--" + flag, type=Path, required=flag != "verify")
    args = parser.parse_args()
    require(
        all(p is None or p.is_absolute() for p in vars(args).values()),
        "absolute paths required",
    )
    raw = s.encode(study(args)) + b"\n"
    require(len(raw) <= 65536, "report too large")
    if args.verify:
        require(bounded(args.verify) == raw, "replay mismatch")
    sys.stdout.buffer.write(raw)


if __name__ == "__main__":
    try:
        main()
    except (
        OSError,
        ValueError,
        KeyError,
        subprocess.SubprocessError,
        tarfile.TarError,
    ) as err:
        print("text study refused", err, file=sys.stderr)
        sys.exit(2)
