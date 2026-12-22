"""Reproduce the released AiLangCore collections map probes on macOS arm64."""

import argparse
from pathlib import Path
import platform
import re
import shutil
import struct
import subprocess
import sys
import tarfile
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import execution as e  # noqa: E402

s, require = e.s, e.require
REPLACED = (("alpha", 7), ("beta", 9), ("alpha", 11))
CASES = {
    "empty_count": ((), ("count",), 0),
    "replace_count": (REPLACED, ("count",), 2),
    "replace_get": (REPLACED, ("get", "alpha", -1), 11),
    "member": (REPLACED, ("has", "beta"), 1),
    "absent": (REPLACED, ("has", "missing"), 0),
    "missing": (REPLACED, ("get", "missing", -5), -5),
    "negative": ((("debt", -7),), ("get", "debt", 99), -7),
    "utf8": ((("café", 17), ("cafe\u0301", 23)), ("get", "café", -1), 17),
}
CONTROL = "finish_twice"


def source(name):
    pairs, query, _ = CASES["empty_count" if name == CONTROL else name]
    lines = ["Let(name=b0) { Call(target=collections.mapBuilder) {} }"]
    for i, (key, value) in enumerate(pairs):
        lines.append(
            f"Let(name=b{i + 1}) {{ Call(target=collections.mapBuilderPutStringInt) "
            f'{{ Var(name=b{i}) Lit(value="{key}") Lit(value={value}) }} }}'
        )
    finish = f"Call(target=collections.mapBuilderFinish) {{ Var(name=b{len(pairs)}) }}"
    if name == CONTROL:
        lines.append(f"Let(name=first) {{ {finish} }}")
    lines.append(f"Let(name=m) {{ {finish} }}")
    match query:
        case ("count",):
            lines.append("Return { Call(target=collections.mapCount) { Var(name=m) } }")
        case ("has", key):
            lines.append(
                f'If {{ Call(target=collections.mapHasString) {{ Var(name=m) Lit(value="{key}") }} '
                "Block { Return { Lit(value=1) } } Block { Return { Lit(value=0) } } }"
            )
        case ("get", key, fallback):
            lines.append(
                f"Return {{ Call(target=collections.mapGetStringIntOr) "
                f'{{ Var(name=m) Lit(value="{key}") Lit(value={fallback}) }} }}'
            )
    return (
        'Program {\n  Import(path="./map.aos")\n  Export(name=start)\n'
        "  Let(name=start) {\n    Fn() {\n      Block {\n"
        + "".join(f"        {line}\n" for line in lines)
        + "      }\n    }\n  }\n}\n"
    ).encode()


MAP = "std/collections/map.aos"
HASH = "std/collections/hash.aos"
MANIFEST = "Docs/Stdlib-Baseline-Manifest.tsv"
LOWER = "src/compiler/lower/expressions/map_opcodes.aos"
LINK = "compiler/object_linker_map_opcodes.aos"
SPEC = "SPEC/COLLECTIONS.md"
LIBRARY = (
    MAP,
    HASH,
    "std/core.aos",
    LINK,
    "compiler/bytecode.aos",
    "compiler/object_linker_constant_plan.aos",
    "compiler/object_linker_string_index.aos",
)
WRAPPERS = (
    ("mapBuilder", "", "MapBuilderNew"),
    ("mapBuilderPutStringInt", "builder,key,value", "MapBuilderPutStringInt"),
    ("mapBuilderFinish", "builder", "MapBuilderFinish"),
    ("mapCount", "map", "MapCount"),
    ("mapHasString", "map,key", "MapHasString"),
    ("mapGetStringIntOr", "map,key,fallback", "MapGetStringIntOr"),
)


def exports(text):
    """Match this checkout's top-level spelling, including dotted names."""
    names = re.findall(r"^  Export\(name=([\w.]+)\)$", text, re.M)
    definitions = re.findall(r"^  Let\(name=([\w.]+)\) \{\n    Fn\(", text, re.M)
    require(
        len(names) == len(set(names)) == text.count("Export(") > 0
        and all(definitions.count(name) == 1 for name in names),
        "export/definition mismatch",
    )
    return names


def wrappers(text):
    names = exports(text)
    require(names == ["collections." + name for name, _, _ in WRAPPERS], "map exports")
    rows = {}
    for number, (name, params, primitive) in enumerate(WRAPPERS, start=82):
        symbol = "collections." + name
        args = params.split(",") if params else []
        signature = "params=" + params if args else ""
        variables = "".join(f"Var(name={arg})" for arg in args)
        body = "Let(name=%s){Fn(%s){Block{Return{%s{%s}}}}}" % (
            symbol,
            signature,
            primitive,
            variables,
        )
        require(body in "".join(text.split()), symbol)
        opcode = re.sub(r"(?<!^)([A-Z])", r"_\1", primitive).upper()
        rows[symbol] = dict(
            params=args, primitive=primitive, opcode=opcode, number=number
        )
    return rows


def inventory(upstream, sdk, enc):
    modules = [HASH, MAP]
    for root in (upstream / "src", sdk):
        files = sorted(
            str(f.relative_to(root)) for f in (root / "std/collections").rglob("*.aos")
        )
        require(files == modules, "collection modules")
    for rel in LIBRARY:
        require(s.pin(upstream / "src" / rel) == s.pin(sdk / rel), rel)
    for rel in ("SPEC/IL.md", "SPEC/BYTECODE.md"):
        require(s.pin(upstream / rel) == s.pin(sdk / rel), rel)
    manifest = (upstream / MANIFEST).read_text()
    core = exports((sdk / "std/core.aos").read_text())
    require(
        "src/std/collections/" not in manifest
        and "src/std/core.aos\t" + ",".join(core) in manifest.splitlines(),
        "baseline drift",
    )
    rows = wrappers((sdk / MAP).read_text())
    lower = (upstream / LOWER).read_text()
    linker = (sdk / LINK).read_text()
    il = (upstream / "SPEC/IL.md").read_text()
    spec = (upstream / "SPEC/BYTECODE.md").read_text()
    for row in rows.values():
        primitive, opcode, number = row["primitive"], row["opcode"], row["number"]
        require(
            f"| `{primitive}` | none | `{len(row['params'])}` |" in il
            and f"| `{opcode}` | {number} |" in spec
            and f'Lit(value="{primitive}") }} Block {{ Return {{ Lit(value="{opcode}")'
            in lower
            and f'Lit(value="{opcode}") }} Block {{ Return {{ Lit(value={number})'
            in linker,
            opcode,
        )
    contract = (upstream / SPEC).read_text()
    return dict(
        specifiedModules=re.findall(r"^- `std\.collections\.(\w+)`:", contract, re.M),
        specifiedMap=re.findall(
            r"^- `(\w+)`$", contract.split("## Map Contract")[1].split("##")[0], re.M
        ),
        modules=modules,
        hashExports=exports((sdk / HASH).read_text()),
        coreMapExports=[name for name in core if name.startswith("map")],
        mapExports=rows,
        library=s.costs((sdk / MAP).read_bytes(), enc),
        pins={
            p: s.pin(upstream / p)
            for p in (
                MANIFEST,
                LOWER,
                SPEC,
                "SPEC/IL.md",
                "SPEC/BYTECODE.md",
                *("src/" + rel for rel in LIBRARY),
            )
        },
    )


MODES = ("nativeVM", "wasi", "emscripten")
BUILD = dict(exit=0, stdout='Ok#ok1(type=string value="out/app.aibc1")\n', stderr="")
REFUSAL = (
    'Err#err1(code=RUN001 message="AiBC1 execution failed. phase=exec function=main '
    "pc=17 nodeId=unknown opcode=MAP_BUILDER_FINISH callTarget=unknown vmCode=AIVM007 "
    'vmMessage=Type mismatch. detail=MAP_BUILDER_FINISH requires an active builder." nodeId=vm)\n'
)


def expected(name):
    if name == CONTROL:
        return dict(exit=3, stdout="", stderr=REFUSAL)
    value = CASES[name][2]
    return dict(exit=value % 256, stdout=e.ai(value), stderr="")


def classify(name, runs):
    require(set(runs) == set(MODES), (name, "missing or unknown runtime"))
    require(
        len({s.encode(r) for r in runs.values()}) == 1, (name, "runtime disagreement")
    )
    require(
        s.encode(runs["nativeVM"]) == s.encode(expected(name)),
        (name, "unexpected result"),
    )
    return "agreed-runtime-refusal" if name == CONTROL else "agreed-value"


def map_opcodes(raw):
    """Read only the first instruction section of these beta.58 binaries."""
    require(len(raw) >= 28, "truncated header")
    magic, version, flags, sections, kind, size, count = struct.unpack_from(
        "<4s6I", raw
    )
    require(
        (magic, version, flags, kind) == (b"AIBC", 2, 0, 1)
        and sections in (1, 2)
        and size == 4 + 12 * count
        and len(raw) >= 24 + size,
        "unexpected AiBC1 layout",
    )
    return [
        op for op, _ in struct.iter_unpack("<Iq", raw[28 : 24 + size]) if 82 <= op <= 87
    ]


def case(args, sdk, work, name, enc):
    work.mkdir()
    raw = source(name)
    (work / "app.aos").write_bytes(raw)
    shutil.copyfile(sdk / MAP, work / "map.aos")
    restrict = e.sandbox(sdk, work)
    build = e.observation(
        [*restrict, sdk / "ailang", "build", "app.aos", "--no-cache", "--out", "out"],
        work,
        BUILD["exit"],
        BUILD["stdout"],
    )[0]
    bytecode = work / "out/app.aibc1"
    artifact = e.file_info(bytecode)
    ops = map_opcodes(bytecode.read_bytes())
    pairs, query, _ = CASES["empty_count" if name == CONTROL else name]
    lookup = {"count": 85, "has": 86, "get": 87}[query[0]]
    require(ops == [82] + ([83] if pairs else []) + [84, lookup], (name, ops))
    copies = {
        work / "app.aibc1": bytecode,
        work / "invoke.mjs": e.HERE / "invoke.mjs",
        work / "ai.wasm": sdk / e.PAYLOADS[4],
        work / "browser.wasm": sdk / e.PAYLOADS[5],
        work / "aivm.mjs": sdk / e.PAYLOADS[6],
    }
    for dst, src in copies.items():
        shutil.copyfile(src, dst)

    def check_inputs():
        require(
            e.file_info(bytecode) == artifact
            and (work / "app.aos").read_bytes() == raw
            and s.pin(work / "map.aos") == s.pin(sdk / MAP)
            and all(s.pin(dst) == s.pin(src) for dst, src in copies.items()),
            (name, "probe input drift"),
        )

    check_inputs()
    want = expected(name)
    node = [args.node, "--disable-warning=ExperimentalWarning", "invoke.mjs"]
    runs = {}
    for mode, argv in (
        ("nativeVM", [sdk / "bin/aivm-runtime", "run", "app.aibc1"]),
        ("wasi", [*node, "ai"]),
        ("emscripten", [*node, "browser"]),
    ):
        try:
            with bytecode.open("rb") as stream:
                runs[mode] = e.observation(
                    [*restrict, *argv],
                    work,
                    want["exit"],
                    want["stdout"],
                    stdin=stream if mode == "wasi" else None,
                    err=want["stderr"],
                )[0]
        except ValueError as exc:
            raise ValueError((name, mode, exc.args)) from exc
        check_inputs()
    return dict(
        source=dict(text=raw.decode(), **s.costs(raw, enc)),
        expected="refusal" if name == CONTROL else CASES[name][2],
        build=build,
        artifact=artifact,
        mapOpcodes=ops,
        runs=runs,
        classification=classify(name, runs),
    )


def drivers():
    return {
        f: s.pin(e.HERE / f)
        for f in ("map_study.py", "execution.py", "study.py", "sdk.sb", "invoke.mjs")
    }


def pins(args):
    def git(*parts):
        return subprocess.check_output(["git", "-C", args.upstream, *parts]).strip()

    require(
        git("rev-parse", "HEAD").decode() == s.UPSTREAM
        and git("status", "--porcelain") == b"",
        "upstream drift",
    )
    require(s.pin(args.archive) == s.SDK_SHA, "SDK archive drift")
    return dict(
        drivers=drivers(),
        upstream=s.UPSTREAM,
        sdk=s.SDK_SHA,
        package=s.RELEASE,
        node=s.pin(args.node),
        python=s.pin(Path(sys.executable)),
        tokenizer=s.tiktoken.__version__,
        system=platform.system(),
        machine=platform.machine(),
        release=platform.release(),
    )


def study(args):
    tools = pins(args)
    enc = {k: s.tiktoken.get_encoding(k) for k in s.ENCODINGS}
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        base = Path(dest)
        with tarfile.open(args.archive) as ar:
            require(all(m.isfile() or m.isdir() for m in ar), "unexpected entry")
            ar.extractall(base, filter="data")
        sdk = base / s.RELEASE

        def payloads():
            return {f: e.file_info(sdk / f) for f in e.PAYLOADS}

        binaries = payloads()
        api = inventory(args.upstream, sdk, enc)
        cases = {
            name: case(args, sdk, base / name, name, enc) for name in (*CASES, CONTROL)
        }
        require(
            api == inventory(args.upstream, sdk, enc) and binaries == payloads(),
            "SDK drift",
        )
    require(tools == pins(args), "input drift")
    return dict(
        schema="semaprax.ailangcore-maps.v1",
        tools=tools,
        sdk=binaries,
        inventory=api,
        cases=cases,
    )


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for flag in ("node", "archive", "upstream", "scratch", "verify"):
        parser.add_argument("--" + flag, type=Path, required=flag != "verify")
    args = parser.parse_args()
    require(
        all(p is None or p.is_absolute() for p in vars(args).values()),
        "absolute paths required",
    )
    raw = s.encode(study(args)) + b"\n"
    require(len(raw) <= 65536, "archive too large")
    if args.verify:
        with args.verify.open("rb") as stream:
            require(stream.read(65537) == raw, "replay mismatch")
    sys.stdout.buffer.write(raw)


if __name__ == "__main__":
    main()
