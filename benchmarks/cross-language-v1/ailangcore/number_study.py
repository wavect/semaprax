"""Reproduce the numeric boundary and full application source comparisons locally."""

import argparse
import json
from pathlib import Path
import re
import shutil
import sys
import tarfile
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import text as t  # noqa: E402

s, e, require = t.s, t.e, t.require
BASE = "Docs/Stdlib-Baseline-Manifest.tsv"
LITERAL = t.PROJECT / "literals"
CURSOR = t.PROJECT / "src/cursor.spx"
MATCHED = tuple(t.CASES)[:5]
PAIRS = ((8, 2), (7, 2), (-7, 2), (7, -2), (-7, -2), (7, 0))


def exports(manifest, source, name):
    key = f"src/std/{name}.aos\t"
    rows = [
        r[len(key) :].split(",") for r in manifest.splitlines() if r.startswith(key)
    ]
    names = re.findall(r"^  Export\(name=(\w+)\)$", source, re.M)
    definitions = re.findall(r"^  Let\(name=(\w+)\) \{\s+Fn\(", source, re.M)
    require(
        rows == [names]
        and len(set(names)) == len(names) > 0
        and all(definitions.count(n) == 1 for n in names),
        "numeric export drift",
    )
    return names


def inventory(upstream, sdk):
    manifest = upstream / BASE
    out = {"manifest": s.pin(manifest)}
    for name in ("number", "math", "core", "str"):
        rel = f"std/{name}.aos"
        src = upstream / "src" / rel
        require(s.pin(src) == s.pin(sdk / rel), "release stdlib drift")
        out[name] = dict(sha256=s.pin(src))
        if name in ("number", "math"):
            out[name]["exports"] = exports(manifest.read_text(), src.read_text(), name)
    return out


def ai_source(expr):
    dep = '  Import(path="./number.aos")\n' if "Call(" in expr else ""
    return (
        """Program {
%s  Export(name=start)
  Let(name=start) {
    Fn(params=args) {
      Block { Return { %s } }
    }
  }
}
"""
        % (dep, expr)
    ).encode()


def programs():
    for op in ("Div", "Mod"):
        for a, b in PAIRS:
            expr = f"{op} {{ Lit(value={a}) Lit(value={b}) }}"
            key = f"{op.lower()}:{a}:{b}"
            if not b:
                yield key, expr, op
            elif op == "Mod":
                yield key, expr, (abs(a) % abs(b)) * (-1 if a < 0 else 1)
            elif a % b == 0:
                yield key, expr, a // b
            else:
                yield key, expr, None
                yield "scaled:" + key, f"Mul {{ {expr} Lit(value={b}) }}", a
    for func in ("floor", "ceil", "round", "truncate"):
        for a in (-7, 7):
            ratio = f"Div {{ Lit(value={a}) Lit(value=2) }}"
            yield (
                f"{func}:{a}",
                f"Mul {{ Call(target={func}) {{ {ratio} }} Lit(value=2) }}",
                a,
            )
    for text, answer in [("-1", -1), ("+1", 999), ("007", 7), ("7x", 999), ("-", 999)]:
        yield (
            "parse:" + text,
            f'Call(target=parseNumberOr) {{ Lit(value="{text}") Lit(value=999) }}',
            answer,
        )


def expected(value):
    if isinstance(value, str):
        op = value.upper()
        msg = (
            f'Err#err1(code=RUN001 message="AiBC1 execution failed. phase=exec function=main pc=7 '
            f"nodeId=unknown opcode={op}_NUM callTarget=unknown vmCode=AIVM007 vmMessage=Type mismatch. "
            f'detail={op} requires non-zero divisor." nodeId=vm)\n'
        )
        return dict(exit=3, stdout="", stderr=msg)
    if value is None:
        return dict(exit=0, stdout="", stderr="")
    return dict(exit=value % 256, stdout=e.ai(value), stderr="")


def describe(raw, enc):
    return dict(text=raw.decode(), **s.costs(raw, enc))


def ai_runs(args, sdk, base, enc):
    out = {}
    for i, (name, expr, value) in enumerate(programs()):
        w = base / f"number{i}"
        w.mkdir()
        raw = ai_source(expr)
        (w / "app.aos").write_bytes(raw)
        if "Call(" in expr:
            for leaf in ("number.aos", "str.aos", "core.aos"):
                shutil.copyfile(sdk / "std" / leaf, w / leaf)
        restrict = e.sandbox(sdk, w)
        build = e.observation(
            [
                *restrict,
                sdk / "ailang",
                "build",
                "app.aos",
                "--no-cache",
                "--out",
                "out",
            ],
            w,
            0,
            'Ok#ok1(type=string value="out/app.aibc1")\n',
        )[0]
        bytecode = w / "out/app.aibc1"
        shutil.copyfile(bytecode, w / "app.aibc1")
        for path, leaf in zip(
            e.PAYLOADS[4:], ("ai.wasm", "browser.wasm", "aivm.mjs"), strict=True
        ):
            shutil.copyfile(sdk / path, w / leaf)
        shutil.copyfile(e.HERE / "invoke.mjs", w / "invoke.mjs")
        runs = {}
        want = expected(value)
        for mode in ("nativeVM", "ai", "browser"):
            argv = (
                [sdk / "bin/aivm-runtime", "run", "app.aibc1"]
                if mode == "nativeVM"
                else [
                    args.node,
                    "--disable-warning=ExperimentalWarning",
                    "invoke.mjs",
                    mode,
                ]
            )
            try:
                with bytecode.open("rb") as stream:
                    runs[mode] = e.observation(
                        [*restrict, *argv],
                        w,
                        want["exit"],
                        want["stdout"],
                        stdin=stream if mode == "ai" else None,
                        err=want["stderr"],
                    )[0]
            except ValueError as exc:
                raise ValueError((name, mode, exc.args)) from exc
        require(
            s.pin(bytecode) == s.pin(w / "app.aibc1")
            and (w / "app.aos").read_bytes() == raw,
            "AiLang drift",
        )
        out[name] = dict(
            source=describe(raw, enc),
            build=build,
            artifact=e.file_info(bytecode),
            runs=runs,
        )
    return out


def literal_source(key):
    # These are complete entry modules, including the import and stable ID.
    _, func, expr, _ = t.CASES[key]
    name = {"byte_at": "byte", "byte_offset": "offset", "scalar_at": "point"}.get(
        func, func
    )
    use = f'use function @id("text.{name}") from text as {name};\n'
    if key == "width":
        use = ""
        name = "str_len_bytes"
    expr = expr.replace(func, name).replace("input", f'str"{t.MESSAGE}"')
    return (
        "module app;\n"
        + use
        + '\n@id("app.main")\nfn main() -> i64\n{\n    '
        + expr
        + "\n}\n"
    ).encode()


def setup():
    return {
        "cursor.spx": CURSOR,
        "semaprax.toml": LITERAL / "semaprax.toml.in",
        "tests.spx": LITERAL / "tests.spx",
        "text.spx": LITERAL / "text.spx",
    }


def literal_runs(args, work, key, raw):
    app = work / "app"
    app.mkdir()
    for dest, path in setup().items():
        shutil.copyfile(path, app / dest)
    path = app / "app.spx"
    path.write_bytes(raw)

    def sp(*cmd):
        return s.invoke([args.compiler, *cmd], work)

    def query():
        return sp("query", "app", "--id", "app.main", "--json")

    before = query()
    meta = json.loads(before)
    checked = json.loads(sp("check", "app", "--json"))
    require(
        checked["status"] == "verified"
        and checked["revision"] == meta["project_revision"],
        "entry revision",
    )
    (row,) = meta["matches"]
    require(
        row["id"] == "app.main" and row["persistent"] and not row["effects"],
        "entry identity",
    )
    sp("fmt", "app")
    sp("fmt", "app", "--check")
    if key == "count":
        require((LITERAL / "app.spx").read_bytes() == raw, "sample drift")
        e.observation([args.compiler, "test", "app"], work, 0, "project tests passed\n")
    want = f"{t.CASES[key][-1]}\n"
    results = dict(
        interpreter=e.observation([args.compiler, "run", "app"], work, 0, want)[0]
    )
    e.observation([args.emit], work, 0, "")
    e.observation(["/usr/bin/clang", "-O2", "entry.c", "-o", "native"], work, 0, "")
    results["native"] = e.observation(["./native"], work, 0, want)[0]
    results["wasm"] = e.observation([args.node, e.HERE / "static.mjs"], work, 0, want)[
        0
    ]
    require(before == query() and path.read_bytes() == raw, "entry drift")
    return dict(
        graph=meta["graph_revision"],
        revision=checked["revision"],
        calls=row["calls"],
        runs=results,
        artifacts={
            name: e.file_info(work / name)
            for name in ("entry.c", "native", "entry.wasm")
        },
    )


def text_runs(args, sdk, base, enc):
    out = {}
    for key in MATCHED:
        work = base / key
        work.mkdir()
        ai, old = t.sources(key)
        raw = literal_source(key)
        # Keep spaces within the literals intact. Collapse indentation only.
        flat = (
            " ".join(line.strip() for line in ai.decode().splitlines()) + "\n"
        ).encode()
        record = dict(
            source={
                k: describe(v, enc)
                for k, v in (
                    ("ailang", ai),
                    ("oneLine", flat),
                    ("previous", old),
                    ("literal", raw),
                )
            }
        )
        for label, program in (("ailang", ai), ("oneLine", flat)):
            aw = work / label
            aw.mkdir()
            record[label] = t.run_ai(args, sdk, aw, key, program)
        record["literal"] = literal_runs(args, work, key, raw)
        out[key] = record
    return out


def pins(args):
    out = e.pins(args)
    for path in [
        Path(__file__),
        e.HERE / "emit_entry.rs",
        e.HERE / "static.mjs",
        e.HERE / "quotients.py",
        e.HERE / "text.py",
        LITERAL / "app.spx",
        *setup().values(),
        e.ROOT / "std/data-json-utf8/src/utf8.spx",
    ]:
        out["drivers"][str(path.relative_to(e.ROOT))] = s.pin(path)
    out.update(
        emit=s.pin(args.emit),
        clang=s.pin(Path("/usr/bin/clang")),
        tokenizer=s.tiktoken.__version__,
    )
    return out


def study(args):
    import quotients

    tools = pins(args)
    enc = {k: s.tiktoken.get_encoding(k) for k in s.ENCODINGS}
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        base = Path(dest)
        with tarfile.open(args.archive) as ar:
            require(all(m.isfile() or m.isdir() for m in ar), "unexpected entry")
            ar.extractall(base, filter="data")
        sdk = base / s.RELEASE
        inventory_data = inventory(args.upstream, sdk)
        data = text_runs(args, sdk, base, enc)
        ai = ai_runs(args, sdk, base, enc)
        require(inventory_data == inventory(args.upstream, sdk), "source drift")
        work = base / "spx"
        work.mkdir()
        sp = quotients.run(args.compiler, args.node, work, enc)
    require(tools == pins(args), "input drift")
    return dict(
        schema="semaprax.ailangcore-numbers.v1",
        tools=tools,
        inventory=inventory_data,
        ailang=ai,
        semaprax=sp,
        text=data,
        setup={dest: s.costs(p.read_bytes(), enc) for dest, p in setup().items()},
    )


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for flag in (
        "node",
        "archive",
        "upstream",
        "compiler",
        "emit",
        "scratch",
        "verify",
    ):
        parser.add_argument("--" + flag, type=Path, required=flag != "verify")
    args = parser.parse_args()
    require(
        all(p is None or p.is_absolute() for p in vars(args).values()),
        "absolute paths required",
    )
    raw = s.encode(study(args)) + b"\n"
    require(len(raw) <= 131072, "archive too large")
    if args.verify:
        with args.verify.open("rb") as stream:
            require(stream.read(131073) == raw, "replay mismatch")
    sys.stdout.buffer.write(raw)


if __name__ == "__main__":
    main()
